use crate::{compositor::Server, registry::Mode};
use smithay::wayland::selection::SelectionTarget;
use smithay::{
    delegate_xwayland_shell,
    reexports::{
        calloop::LoopHandle,
        wayland_server::{DisplayHandle, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Rectangle},
    wayland::xwayland_shell::*,
    xwayland::{XWayland, XWaylandEvent, xwm::*},
};
use std::{os::fd::OwnedFd, process::Stdio};

pub struct XWindow {
    pub surface: WlSurface,
    pub x11: X11Surface,
    pub pid: Option<u32>,
}

pub struct XPopup {
    pub surface: WlSurface,
    pub x11: X11Surface,
    pub pid: Option<u32>,
    pub parent: Option<X11Window>,
}

fn client_pid(x: &X11Surface) -> Option<u32> {
    x.pid()
        .filter(|&p| p != 0)
        .or_else(|| x.get_client_pid().ok().filter(|&p| p != 0))
}

fn window_group(x: &X11Surface) -> Option<X11Window> {
    x.hints().and_then(|h| h.window_group).filter(|&g| g != 0)
}

fn rect_distance_sq(a: Rectangle<i32, Logical>, b: Rectangle<i32, Logical>) -> i64 {
    let dx = (a.loc.x - (b.loc.x + b.size.w))
        .max(b.loc.x - (a.loc.x + a.size.w))
        .max(0) as i64;
    let dy = (a.loc.y - (b.loc.y + b.size.h))
        .max(b.loc.y - (a.loc.y + a.size.h))
        .max(0) as i64;
    dx * dx + dy * dy
}

impl Server {
    fn x_request(&mut self, x: X11Surface, m: Mode, on: bool) {
        if let Some(w) = self
            .xwindows
            .iter()
            .find(|w| w.x11.window_id() == x.window_id())
        {
            self.requests.push((w.surface.clone(), m, on))
        }
    }
    fn resolve_transient(&self, start: &X11Surface) -> Option<X11Window> {
        let mut target = start.is_transient_for()?;
        for _ in 0..8 {
            if self.xwindows.iter().any(|w| w.x11.window_id() == target) {
                return Some(target);
            }
            let parent_or = self.xpopups.iter().find(|p| p.x11.window_id() == target)?;
            if let Some(parent) = parent_or.parent
                && self.xwindows.iter().any(|w| w.x11.window_id() == parent)
            {
                return Some(parent);
            }
            target = parent_or.x11.is_transient_for()?;
        }
        None
    }
    fn resolve_x11_parent(&self, x: &X11Surface, pid: Option<u32>) -> Option<X11Window> {
        if let Some(parent) = self.resolve_transient(x) {
            return Some(parent);
        }
        let group = window_group(x);
        let group_matches: Vec<&XWindow> = group
            .map(|g| {
                self.xwindows
                    .iter()
                    .filter(|w| window_group(&w.x11) == Some(g))
                    .collect()
            })
            .unwrap_or_default();
        let candidates: Vec<&XWindow> = if !group_matches.is_empty() {
            group_matches
        } else if let Some(p) = pid {
            self.xwindows.iter().filter(|w| w.pid == Some(p)).collect()
        } else {
            self.xwindows.iter().collect()
        };
        if candidates.is_empty() {
            return None;
        }
        if candidates.len() == 1 {
            return Some(candidates[0].x11.window_id());
        }
        if let Some((hit_id, _)) = self.hit
            && let Some(w) = candidates
                .iter()
                .find(|w| self.registry.id(&w.surface) == Some(hit_id))
        {
            return Some(w.x11.window_id());
        }
        if let Some(last) = self.last_x11_toplevel
            && let Some(w) = candidates.iter().find(|w| w.x11.window_id() == last)
        {
            return Some(w.x11.window_id());
        }
        let focused = self.seat.get_keyboard().and_then(|k| k.current_focus());
        if let Some(w) = candidates
            .iter()
            .find(|w| focused.as_ref() == Some(&w.surface) || w.x11.is_activated())
        {
            return Some(w.x11.window_id());
        }
        let geo = x.geometry();
        candidates
            .iter()
            .rev()
            .min_by_key(|w| rect_distance_sq(w.x11.geometry(), geo))
            .map(|w| w.x11.window_id())
    }
    pub(crate) fn resolve_unbound_xpopups(&mut self) {
        for i in 0..self.xpopups.len() {
            if self.xpopups[i].parent.is_none() {
                let x = self.xpopups[i].x11.clone();
                let pid = self.xpopups[i].pid;
                self.xpopups[i].parent = self.resolve_x11_parent(&x, pid);
            }
        }
    }
    pub fn remove_x11_window(&mut self, win_id: X11Window) {
        if self.last_x11_toplevel == Some(win_id) {
            self.last_x11_toplevel = None;
        }
        self.xwindows.retain(|x| {
            if x.x11.window_id() == win_id {
                self.registry.remove(&x.surface);
                false
            } else {
                true
            }
        });
        self.xpopups.retain(|p| p.x11.window_id() != win_id);
    }
    fn restack_xpopup(&mut self, w: &X11Surface, above: Option<X11Window>) {
        let Some(pos) = self
            .xpopups
            .iter()
            .position(|p| p.x11.window_id() == w.window_id())
        else {
            return;
        };
        match above {
            None => {
                let item = self.xpopups.remove(pos);
                self.xpopups.insert(0, item);
            }
            Some(sib) if sib != w.window_id() => {
                if let Some(sib_pos) = self.xpopups.iter().position(|p| p.x11.window_id() == sib) {
                    let item = self.xpopups.remove(pos);
                    let target = if pos < sib_pos { sib_pos } else { sib_pos + 1 };
                    self.xpopups.insert(target, item);
                }
            }
            _ => {}
        }
    }
}
pub fn start(d: &DisplayHandle, handle: LoopHandle<'static, Server>) -> anyhow::Result<String> {
    let (x, client) = XWayland::spawn(
        d,
        None,
        std::iter::empty::<(&str, &str)>(),
        true,
        Stdio::null(),
        Stdio::inherit(),
        |_| {},
    )?;
    let name = format!(":{}", x.display_number());
    let h = handle.clone();
    handle
        .insert_source(x, move |e, _, server| match e {
            XWaylandEvent::Ready { x11_socket, .. } => {
                match X11Wm::start_wm(h.clone(), x11_socket, client.clone()) {
                    Ok(wm) => server.wm = Some(wm),
                    Err(e) => eprintln!("XWM: {e}"),
                }
            }
            XWaylandEvent::Error => eprintln!("XWayland failed to start"),
        })
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(name)
}
impl XWaylandShellHandler for Server {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xshell
    }
    fn surface_associated(&mut self, _: XwmId, s: WlSurface, w: X11Surface) {
        let win_id = w.window_id();
        self.xwindows.retain(|old| old.x11.window_id() != win_id);
        self.xpopups.retain(|old| old.x11.window_id() != win_id);
        let pid = client_pid(&w);
        if w.is_override_redirect() {
            let parent = self.resolve_x11_parent(&w, pid);
            self.xpopups.push(XPopup {
                surface: s,
                x11: w,
                pid,
                parent,
            });
        } else {
            self.xwindows.push(XWindow {
                surface: s,
                x11: w,
                pid,
            });
        }
    }
}
delegate_xwayland_shell!(Server);
pub fn constrained(
    w: &X11Surface,
    x: i32,
    y: i32,
) -> smithay::utils::Size<i32, smithay::utils::Logical> {
    let min = w.min_size().unwrap_or_default();
    let max = w.max_size().unwrap_or((i32::MAX, i32::MAX).into());
    (
        crate::compositor::limit(x, min.w, max.w),
        crate::compositor::limit(y, min.h, max.h),
    )
        .into()
}
impl XwmHandler for Server {
    fn xwm_state(&mut self, _: XwmId) -> &mut X11Wm {
        self.wm.as_mut().unwrap()
    }
    fn fullscreen_request(&mut self, _: XwmId, x: X11Surface) {
        self.x_request(x, Mode::Fullscreen, true)
    }
    fn unfullscreen_request(&mut self, _: XwmId, x: X11Surface) {
        self.x_request(x, Mode::Fullscreen, false)
    }
    fn maximize_request(&mut self, _: XwmId, x: X11Surface) {
        self.x_request(x, Mode::Maximized, true)
    }
    fn unmaximize_request(&mut self, _: XwmId, x: X11Surface) {
        self.x_request(x, Mode::Maximized, false)
    }
    fn new_window(&mut self, _: XwmId, _: X11Surface) {}
    fn new_override_redirect_window(&mut self, _: XwmId, _: X11Surface) {}
    fn map_window_request(&mut self, _: XwmId, w: X11Surface) {
        if let Some([x, y]) = self.initial_size
            && matches!(w.window_type(), None | Some(WmWindowType::Normal))
            && w.is_transient_for().is_none()
        {
            let game = crate::ui::shell::games::owner(&w.class());
            let [x, y] = if game.is_some() {
                crate::geom::OUTPUT
            } else {
                [x, y]
            };
            let mut rect = w.geometry();
            rect.size = constrained(&w, x, y);
            if let Err(e) = w.configure(rect) {
                eprintln!("X initial configure: {e}")
            }
        }
        if let Err(e) = w.set_mapped(true) {
            eprintln!("X map: {e}")
        }
    }
    fn mapped_override_redirect_window(&mut self, _: XwmId, w: X11Surface) {
        let win_id = w.window_id();
        if let Some(pos) = self
            .xwindows
            .iter()
            .position(|x| x.x11.window_id() == win_id)
        {
            let old = self.xwindows.remove(pos);
            self.registry.remove(&old.surface);
            if self.last_x11_toplevel == Some(win_id) {
                self.last_x11_toplevel = None;
            }
            let parent = self.resolve_x11_parent(&w, old.pid);
            self.xpopups.push(XPopup {
                surface: old.surface,
                x11: w,
                pid: old.pid,
                parent,
            });
        }
    }
    fn unmapped_window(&mut self, _: XwmId, w: X11Surface) {
        if !w.is_override_redirect() {
            let _ = w.set_mapped(false);
        }
        self.remove_x11_window(w.window_id())
    }
    fn destroyed_window(&mut self, _: XwmId, w: X11Surface) {
        self.remove_x11_window(w.window_id())
    }
    fn configure_request(
        &mut self,
        _: XwmId,
        w: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        width: Option<u32>,
        height: Option<u32>,
        _: Option<Reorder>,
    ) {
        let mut r = w.geometry();
        r.loc.x = x.unwrap_or(r.loc.x);
        r.loc.y = y.unwrap_or(r.loc.y);
        if let Some(v) = width {
            r.size.w = v as i32
        }
        if let Some(v) = height {
            r.size.h = v as i32
        }
        if let Err(e) = w.configure(r) {
            eprintln!("X configure: {e}")
        }
    }
    fn configure_notify(
        &mut self,
        _: XwmId,
        w: X11Surface,
        _: Rectangle<i32, Logical>,
        above: Option<u32>,
    ) {
        if w.is_override_redirect() {
            self.restack_xpopup(&w, above);
        }
    }
    fn property_notify(&mut self, _: XwmId, w: X11Surface, property: WmWindowProperty) {
        let win_id = w.window_id();
        match property {
            WmWindowProperty::TransientFor if w.is_override_redirect() => {
                if let Some(parent) = self.resolve_transient(&w)
                    && let Some(p) = self
                        .xpopups
                        .iter_mut()
                        .find(|p| p.x11.window_id() == win_id)
                {
                    p.parent = Some(parent);
                }
            }
            WmWindowProperty::Pid => {
                let pid = client_pid(&w);
                if let Some(x) = self
                    .xwindows
                    .iter_mut()
                    .find(|x| x.x11.window_id() == win_id)
                {
                    x.pid = pid;
                }
                if let Some(p) = self
                    .xpopups
                    .iter_mut()
                    .find(|p| p.x11.window_id() == win_id)
                {
                    p.pid = pid;
                }
            }
            _ => {}
        }
    }
    fn allow_selection_access(&mut self, _: XwmId, selection: SelectionTarget) -> bool {
        selection == SelectionTarget::Clipboard && self.x11_focused()
    }
    fn send_selection(
        &mut self,
        _: XwmId,
        selection: SelectionTarget,
        format: String,
        fd: OwnedFd,
    ) {
        if selection == SelectionTarget::Clipboard {
            self.x11_paste(format, fd)
        }
    }
    fn new_selection(&mut self, _: XwmId, selection: SelectionTarget, formats: Vec<String>) {
        if selection == SelectionTarget::Clipboard {
            self.x11_selection(formats)
        }
    }
    fn cleared_selection(&mut self, _: XwmId, selection: SelectionTarget) {
        if selection == SelectionTarget::Clipboard {
            self.x11_cleared()
        }
    }
    fn resize_request(&mut self, _: XwmId, _: X11Surface, _: u32, _: ResizeEdge) {}
    fn move_request(&mut self, _: XwmId, w: X11Surface, _: u32) {
        self.moving = w.wl_surface()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rect_distance() {
        let a = Rectangle::new((100, 100).into(), (200, 100).into());
        let overlap = Rectangle::new((150, 180).into(), (100, 100).into());
        let touching = Rectangle::new((100, 200).into(), (100, 50).into());
        let below = Rectangle::new((100, 205).into(), (100, 50).into());
        let diag = Rectangle::new((303, 204).into(), (50, 50).into());
        assert_eq!(rect_distance_sq(a, overlap), 0);
        assert_eq!(rect_distance_sq(a, touching), 0);
        assert_eq!(rect_distance_sq(a, below), 25);
        assert_eq!(rect_distance_sq(a, diag), 25);
    }
}
