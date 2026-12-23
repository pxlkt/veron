use super::*;
use smithay::desktop::PopupManager;

/// An app nobody can see.
fn headless() -> Result<App> {
    App::new(None::<fn(_) -> _>)
}
#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn gtk_pointer() -> Result<()> {
    let mut app = headless()?;

    let _child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/client.py")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );

    let mut frame = 0;
    let mut menus = [false; 2];
    let mut extended = false;
    let mut resized = false;
    let mut samples = 0;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(9) {
        app.tick(start.elapsed().as_millis() as _, |server, pointer| {
            if let Some((&id, w)) = server.registry.windows.first_key_value().filter(settled) {
                let h = w.geometry.size.h;
                let popup = PopupManager::popups_for_surface(&w.surface).any(|(p, _)| {
                    smithay::desktop::utils::bbox_from_surface_tree(p.wl_surface(), (0, 0))
                        .size
                        .w
                        > 0
                });
                if popup {
                    menus[usize::from(frame >= 100)] = true;
                    extended |= w.bounds.size.h > h;
                }
                if matches!(frame, 25 | 65 | 95 | 135 | 195 | 240) {
                    eprintln!(
                        "frame {frame} {:?} {:?} popup={popup} layers={}",
                        w.geometry,
                        w.bounds,
                        w.layers.len()
                    );
                }
                if matches!(frame, 95 | 195) {
                    assert!(!popup, "outside click must dismiss popup");
                }
                let up = if matches!(frame,65..=95|155..=195) {
                    1.
                } else {
                    h as f32 * 0.25 * geom::M * if frame < 100 { 1. } else { -1. }
                };
                let pose = geom::Pose(w.transform).translate_local(0., up, 0.5);
                let mut sample = input::Sample {
                    poses: [Some(pose), Some(pose)],
                    ..Default::default()
                };
                // A grip tap right-clicks the entry; a left trigger
                // clicks off the menu and opens the drop-down.
                sample.grips[1] = (25..28).contains(&frame);
                let click = matches!(frame,70..=73|110..=114|165..=169);
                sample.clicks[0] = click;
                sample.buttons[0] = click;
                if frame == 40 {
                    sample.scroll = [0., 1.]
                }
                pointer.deliver(server, sample, frame * 10);
                if frame == 5 {
                    server.registry.command(registry::Command::Focus(Some(id)));
                    for down in [true, false] {
                        server
                            .registry
                            .command(registry::Command::Key(30, down, frame * 10));
                    }
                }
                if frame == 200 {
                    server.registry.request_size(id, 380, 180)
                }
                if frame > 205 && h == 180 {
                    resized = true
                }
                frame += 1;
            }
            Ok(())
        })?;
        let backend = &mut app.backend;

        if matches!(frame, 20 | 55 | 145 | 235) {
            let texture = backend.texture(1);
            let pixels = texture.pixels()?;
            let opaque = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] != 0)
                .count();
            eprintln!("GPU readback {:?} {opaque} visible pixels", texture.size);
            assert!(opaque > 0);
            samples += 1;
        }

        if frame > 245 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(menus, [true, true]);
    assert!(extended);
    assert!(resized);
    assert_eq!(samples, 4);
    Ok(())
}

/// A window that has finished rising into place.
fn settled((_, w): &(&registry::Id, &registry::Window)) -> bool {
    w.scale == 1. && w.opacity == 1.
}
/// A ray straight at a point of a window, in logical pixels, from half a
/// meter in front of it, however its row tilts it.
fn aim_pose(w: &registry::Window, px: f64, py: f64) -> registry::Matrix {
    let scale = geom::M;
    let dx = (px - (w.geometry.loc.x as f64 + w.geometry.size.w as f64 * 0.5)) as f32 * scale;
    let dy = -(py - (w.geometry.loc.y as f64 + w.geometry.size.h as f64 * 0.5)) as f32 * scale;
    geom::Pose(w.transform).translate_local(dx, dy, 0.5)
}

#[test]
#[ignore = "needs Vulkan, Xwayland, PyGObject and GTK3"]
fn x11_override_redirect() -> Result<()> {
    let mut app = headless()?;

    let xdisplay = app.x11()?;
    let start = Instant::now();
    while app.server.wm.is_none() && start.elapsed() < Duration::from_secs(5) {
        app.tick(0, |_, _| Ok(()))?;
    }
    anyhow::ensure!(app.server.wm.is_some(), "XWayland did not become ready");

    let child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/x11_menu.py")
            .env("GDK_BACKEND", "x11")
            .env("DISPLAY", &xdisplay)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .stdout(std::process::Stdio::piped())
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );

    let mut frame = 0u32;
    let mut menu_seen = false;
    let mut menu_pixels_ok = false;
    let mut menu_clicked = false;
    let mut menu_unmapped = false;
    let mut parent_green = false;
    let mut menu_click_frame = None;
    let deadline = Instant::now();
    while deadline.elapsed() < Duration::from_secs(10) {
        app.tick(frame * 10, |server, pointer| {
            assert!(
                server.registry.windows.len() <= 1,
                "override-redirect window must never create its own panel (got {})",
                server.registry.windows.len()
            );
            if let Some((&id, w)) = server.registry.windows.first_key_value() {
                let g = w.geometry;
                let b = w.bounds;
                let has_or = !server.xpopups.is_empty();
                if has_or && b.size.h > g.size.h {
                    menu_seen = true;
                    if menu_click_frame.is_none() {
                        menu_click_frame = Some(frame + 10);
                    }
                }
                if menu_clicked && !has_or && b == g {
                    menu_unmapped = true;
                }
                let (px, py, click) = if let Some(cf) = menu_click_frame
                    && !menu_unmapped
                {
                    let target_x = (b.loc.x + b.size.w.min(120) / 2) as f64;
                    let target_y = (g.loc.y + g.size.h + (b.size.h - g.size.h) / 2) as f64;
                    let pressed = (cf..cf + 4).contains(&frame);
                    if frame == cf + 4 {
                        menu_clicked = true;
                    }
                    (target_x, target_y, pressed)
                } else {
                    let pressed = (20..24).contains(&frame);
                    (g.size.w as f64 * 0.5, g.size.h as f64 * 0.5, pressed)
                };
                let pose = aim_pose(w, px, py);
                let mut sample = input::Sample {
                    poses: [Some(pose), Some(pose)],
                    ..Default::default()
                };
                sample.buttons[0] = click;
                pointer.deliver(server, sample, frame * 10);
                if let Some(cf) = menu_click_frame
                    && frame == cf
                {
                    let hit = server.hit.expect("pointer must hit overhanging OR menu");
                    assert_eq!(hit.0, id);
                    assert!(
                        hit.1[1] >= g.size.h as f64,
                        "hit must be inside overhanging menu, got {:?}",
                        hit.1
                    );
                }
                frame += 1;
            }
            Ok(())
        })?;
        let backend = &mut app.backend;
        let server = &app.server;

        if let Some((&id, w)) = server.registry.windows.first_key_value() {
            if menu_seen && !menu_pixels_ok && w.bounds.size.h > w.geometry.size.h {
                let tex = backend.texture(id);
                let pixels = tex.pixels()?;
                let width = tex.size[0] as usize;
                let height = tex.size[1] as usize;
                let mut red_overhang = 0usize;
                for y in (w.geometry.size.h as usize)..height {
                    for x in 0..width {
                        let p = &pixels[(y * width + x) * 4..][..4];
                        if p[0] > 200 && p[1] < 80 && p[2] < 80 && p[3] > 200 {
                            red_overhang += 1;
                        }
                    }
                }
                eprintln!(
                    "X11 OR readback {:?} bounds={:?} xpopups={} layers={} red_overhang={red_overhang}",
                    tex.size,
                    w.bounds,
                    server.xpopups.len(),
                    w.layers.len()
                );
                if red_overhang > 500 {
                    menu_pixels_ok = true;
                }
            }
            if menu_unmapped && !parent_green {
                let tex = backend.texture(id);
                let pixels = tex.pixels()?;
                let green = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[1] > 200 && p[0] < 80 && p[2] < 80 && p[3] > 200)
                    .count();
                eprintln!(
                    "X11 post-unmap readback {:?} bounds={:?} green={green}",
                    tex.size, w.bounds
                );
                if green > 5000 {
                    parent_green = true;
                    break;
                }
            }
        }

        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(menu_seen, "expected X11 override-redirect menu to map");
    assert!(
        menu_pixels_ok,
        "expected overhanging menu pixels inside parent texture"
    );
    assert!(
        menu_unmapped,
        "expected menu to unmap after clicking menu item"
    );
    assert!(
        parent_green,
        "expected clicking overhanging menu item to activate it"
    );
    let mut child = scopeguard::ScopeGuard::into_inner(child);
    let _ = child.kill();
    let out = child.wait_with_output()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("MENU_ACTIVATED"),
        "expected GTK3 menu item activation, stdout={stdout:?}"
    );
    Ok(())
}

#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn cursor_clips_to_bounds() -> Result<()> {
    let mut app = headless()?;

    let _child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/client.py")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );

    let mut frame = 0u32;
    let mut base_bounds = None;
    let mut base_size = None;
    let mut base_transform = None;
    let mut cursor_overhung = false;
    let mut center_corner_pixels: Option<Vec<u8>> = None;
    let mut edge_corner_pixels: Option<Vec<u8>> = None;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(9) {
        app.tick(start.elapsed().as_millis() as _, |server, pointer| {
            if let Some((&id, w)) = server.registry.windows.first_key_value().filter(settled) {
                let g = w.geometry;
                let (px, py) = match frame {
                    0..=29 => (g.size.w as f64 * 0.5, g.size.h as f64 * 0.5),
                    30..=44 => (1., 1.),
                    45..=59 => (g.size.w as f64 - 2., 1.),
                    60..=74 => (1., g.size.h as f64 - 2.),
                    _ => (g.size.w as f64 - 2., g.size.h as f64 - 2.),
                };
                if frame >= 15 {
                    let b = *base_bounds.get_or_insert(w.bounds);
                    let sz = *base_size.get_or_insert(w.size());
                    let tr = *base_transform.get_or_insert(w.picture_pose());
                    assert_eq!(
                        w.bounds, b,
                        "cursor must not expand panel bounds at frame {frame}"
                    );
                    assert_eq!(
                        w.size(),
                        sz,
                        "cursor must not change panel size at frame {frame}"
                    );
                    assert_eq!(
                        w.picture_pose(),
                        tr,
                        "cursor must not shift the picture at frame {frame}"
                    );
                    if w.layers.len() >= 2 {
                        let cursor_rect = w.layers.last().unwrap().rect;
                        if cursor_rect.loc.x < w.bounds.loc.x
                            || cursor_rect.loc.y < w.bounds.loc.y
                            || cursor_rect.loc.x + cursor_rect.size.w
                                > w.bounds.loc.x + w.bounds.size.w
                            || cursor_rect.loc.y + cursor_rect.size.h
                                > w.bounds.loc.y + w.bounds.size.h
                        {
                            cursor_overhung = true;
                        }
                    }
                }
                let pose = aim_pose(w, px, py);
                let sample = input::Sample {
                    poses: [Some(pose), Some(pose)],
                    ..Default::default()
                };
                pointer.deliver(server, sample, frame * 10);
                frame += 1;
                let _ = id;
            }
            Ok(())
        })?;
        let backend = &mut app.backend;
        let server = &app.server;

        if let Some((&id, w)) = server.registry.windows.first_key_value() {
            if frame == 25 {
                let tex = backend.texture(id);
                assert_eq!(tex.size, w.size());
                center_corner_pixels = Some(tex.pixels()?);
            }
            if frame == 85 {
                let tex = backend.texture(id);
                assert_eq!(tex.size, w.size());
                eprintln!(
                    "cursor edge readback {:?} bounds={:?} layers={}",
                    tex.size,
                    w.bounds,
                    w.layers.len()
                );
                edge_corner_pixels = Some(tex.pixels()?);
                break;
            }
        }

        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        cursor_overhung,
        "test must exercise a cursor extending past panel bounds"
    );
    let a = center_corner_pixels.expect("center readback");
    let b = edge_corner_pixels.expect("edge readback");
    assert_eq!(a.len(), b.len());
    assert_ne!(
        a, b,
        "clipped cursor must still composite onto the panel near the edge"
    );
    Ok(())
}

#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn desktop_controls() -> Result<()> {
    let mut app = headless()?;

    app.server.initial_size = Some(layout::DEFAULT);

    let _child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/client.py")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );

    let start = Instant::now();
    let mut resized = false;
    while start.elapsed() < Duration::from_secs(5) {
        app.tick(start.elapsed().as_millis() as _, |_, _| Ok(()))?;
        let server = &mut app.server;
        let pointer = &mut app.pointer;

        if let Some((&id, w)) = server.registry.windows.first_key_value().filter(settled) {
            let size = w.geometry.size;
            if resized {
                if size.w > layout::DEFAULT[0] && size.h > layout::DEFAULT[1] {
                    return Ok(());
                }
            } else {
                assert_eq!([size.w, size.h], layout::DEFAULT);
                server.registry.desktop.environment = environment::Environment::Orrery;

                assert_eq!(
                    server.registry.desktop.environment,
                    environment::Environment::Orrery
                );
                // Straight at a part, from in front of it.
                let aim = |kind| {
                    let part = chrome::parts(&server.registry)
                        .into_iter()
                        .find(|p| p.kind == kind)
                        .unwrap();
                    geom::Pose(part.pose).translate_local(0., 0., 0.5)
                };
                let pill = aim(chrome::Kind::Pill);
                // The bar is a thin line, held by the room around it too.
                let bar = geom::Pose(aim(chrome::Kind::Bar)).translate_local(0.17, 0.03, 0.);
                let mut sample = input::Sample {
                    poses: [Some(pill); 2],
                    ..Default::default()
                };
                let mut tick = 0;
                let mut send = |server: &mut compositor::Server, s: &input::Sample| {
                    tick += 16;
                    ui::prepare(&mut server.registry);
                    pointer.deliver(server, *s, tick);
                    server.commands();
                };
                sample.buttons[0] = true;
                send(server, &sample);
                assert!(server.registry.desktop.layout.drag.is_none());
                sample.buttons[0] = false;
                send(server, &sample);
                for hand in 0..2 {
                    sample.poses[1 - hand] = None;
                    sample.poses[hand] = Some(pill);
                    sample.grips[hand] = true;
                    send(server, &sample);
                    assert!(!server.registry.shown(id));
                    assert!(
                        chrome::parts(&server.registry)
                            .iter()
                            .any(|p| p.kind == chrome::Kind::Pill && p.active)
                    );
                    sample.grips[hand] = false;
                    send(server, &sample);
                    assert!(server.registry.shown(id));
                }
                // The laser is steadied, so it takes a moment to get there.
                let settle = |send: &mut dyn FnMut(&mut compositor::Server, &input::Sample),
                              server: &mut compositor::Server,
                              sample: &input::Sample| {
                    for _ in 0..40 {
                        send(server, sample)
                    }
                };
                sample.poses[1] = Some(bar);
                settle(&mut send, server, &sample);
                sample.grips[1] = true;
                send(server, &sample);
                let far = |server: &compositor::Server| {
                    let at = geom::Pose(server.registry.desktop.layout.tiles()[0].at).origin();
                    geom::dot(at, at).sqrt()
                };
                let before = far(server);
                sample.scroll[1] = -1.;
                settle(&mut send, server, &sample);
                assert!(far(server) > before + 0.01);
                sample.grips[1] = false;
                sample.scroll[1] = 0.;
                send(server, &sample);
                let w = &server.registry.windows[&id];
                let mut corner = aim_pose(w, (size.w + 12) as f64, (size.h + 12) as f64);
                sample.poses[1] = Some(corner);
                settle(&mut send, server, &sample);
                sample.buttons[0] = true;
                send(server, &sample);
                assert!(matches!(
                    server.registry.desktop.layout.drag,
                    Some(layout::Drag::Resize { .. })
                ));
                corner[0][3] += 0.05;
                corner[1][3] -= 0.05;
                sample.poses[1] = Some(corner);
                settle(&mut send, server, &sample);
                sample.buttons[0] = false;
                send(server, &sample);
                resized = true;
            }
        }

        std::thread::sleep(Duration::from_millis(10));
    }
    anyhow::bail!("timed out waiting for the client to resize")
}

#[test]
#[ignore = "Vulkan and GTK4"]
fn fullscreen_roundtrip() -> Result<()> {
    use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;
    use ui::shell::Btn;
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/client.py")
            .env("VERON_TEST_FULLSCREEN", "1")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let start = Instant::now();
    let tick = |app: &mut App, time| app.tick(time, |_, _| Ok(()));
    while app.server.registry.windows.is_empty() && start.elapsed() < Duration::from_secs(5) {
        tick(&mut app, 0)?;
        std::thread::sleep(Duration::from_millis(10))
    }
    let id = *app.server.registry.windows.keys().next().expect("mapped");
    tick(&mut app, 1000)?;
    let r = &mut app.server.registry;
    assert!(r.desktop.frame.iter().any(|s| s.key == "fullscreen"));
    let original = r.windows[&id].transform;
    // Without theater it is fullscreen in its own window, where it was.
    ui::shell::click(r, Btn::Answer(id, false));
    tick(&mut app, 1000)?;
    let r = &mut app.server.registry;
    let top = r.windows[&id].shell.toplevel().unwrap();
    let full = top.with_pending_state(|s| s.states.contains(State::Fullscreen));
    assert!(full && !r.desktop.shell.theater.active());
    assert_eq!(r.windows[&id].transform, original);
    ui::shell::click(r, Btn::Answer(id, true));
    tick(&mut app, 2000)?;
    assert!(app.server.registry.windows[&id].width_m() > 1.2);
    tick(&mut app, 3100)?;
    // Its pictures are unpacked on a thread, in a time of its own.
    while app.backend.world().room.is_none() && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
        tick(&mut app, 3100)?
    }
    let scene = app.backend.world();
    let room = scene.sky.room.expect("the theater's room");
    assert_eq!((room.world, room.amount), (environment::World::Cinema, 1.));
    assert!(scene.room.is_some());
    let r = &mut app.server.registry;
    let screen = r.windows[&id].transform;
    // A snap turn or Face me turns the world, and the theater with it.
    r.desktop.layout.heading += 0.7;
    r.arrange();
    let turned = r.windows[&id].transform;
    assert!(
        (turned[0][3] - screen[0][3]).abs() > 0.5,
        "screen stayed behind the world"
    );
    r.desktop.layout.heading -= 0.7;
    r.arrange();
    assert!(r.desktop.frame.is_empty());
    assert!(r.windows[&id].width_m() > 5.);
    ui::shell::click(r, Btn::Curve);
    ui::shell::click(
        r,
        Btn::Scene(ui::shell::theater::Scene::Ambient(
            environment::Environment::Black,
        )),
    );
    tick(&mut app, 3150)?;
    tick(&mut app, 3750)?;
    let r = &mut app.server.registry;
    assert!(r.windows[&id].curve > 0.);
    assert_eq!(r.desktop.shell.environment, environment::Environment::Black);
    ui::shell::click(r, Btn::Exit);
    tick(&mut app, 5200)?;
    assert!(app.backend.world().room.is_none());
    let r = &app.server.registry;
    assert_eq!(r.windows[&id].transform, original);
    assert_eq!(
        r.desktop.shell.environment,
        environment::Environment::Sclimmer
    );
    assert!(r.desktop.shell.theater.screen.is_none());
    Ok(())
}

#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn radial_copies_into_the_window_under_the_laser() -> Result<()> {
    let mut app = headless()?;
    let _child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/client.py")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let radial = registry::Action::Radial as usize;
    let (mut frame, mut dimmed, mut keys) = (0, false, vec![]);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) && frame < 60 {
        app.tick(start.elapsed().as_millis() as _, |server, pointer| {
            let Some((&id, w)) = server.registry.windows.first_key_value().filter(settled) else {
                return Ok(());
            };
            let size = w.geometry.size;
            let mut sample = input::Sample {
                poses: [
                    None,
                    Some(aim_pose(w, size.w as f64 / 2., size.h as f64 / 2.)),
                ],
                ..Default::default()
            };
            // Hold the right B, push the stick left to Copy, let go.
            sample.radial[1] = (10..40).contains(&frame);
            sample.buttons[radial] = sample.radial[1];
            if (20..45).contains(&frame) {
                sample.scroll = [-1., 0.]
            }
            let heading = server.registry.desktop.layout.heading;
            pointer.deliver(server, sample, frame * 16);
            assert_eq!(server.registry.desktop.layout.heading, heading);
            dimmed |= frame == 35 && server.registry.desktop.shell.dim > 0.5;
            for c in &server.registry.commands {
                match c {
                    registry::Command::Key(k, true, _) => keys.push(*k),
                    registry::Command::Focus(to) => assert_eq!(*to, Some(id)),
                    _ => {}
                }
            }
            frame += 1;
            Ok(())
        })?;
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(dimmed, "the menu did not open");
    // Ctrl, then C.
    assert_eq!(keys, [29, 46]);
    Ok(())
}

#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn grip_anywhere_holds_the_group_and_the_taskbar_toggles_it() -> Result<()> {
    use ui::shell::Btn;
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/client.py")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let start = Instant::now();
    let mut time = 0;
    let id = loop {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(6), "no window");
        time += 16;
        app.tick(time, |_, _| Ok(()))?;
        if let Some((&id, _)) = app.server.registry.windows.iter().find(settled) {
            break id;
        }
        std::thread::sleep(Duration::from_millis(10))
    };
    let popups = |app: &App| {
        PopupManager::popups_for_surface(&app.server.registry.windows[&id].surface).count()
    };
    // Off to the side, over the drop-down, which a click would open.
    let w = &app.server.registry.windows[&id];
    let g = w.geometry;
    let over = aim_pose(
        w,
        g.loc.x as f64 + g.size.w as f64 * 0.8,
        g.loc.y as f64 + g.size.h as f64 * 0.75,
    );
    let place = |app: &App| app.server.registry.desktop.layout.tiles()[0].at;
    let before = place(&app);
    let mut sample = input::Sample {
        poses: [None, Some(over)],
        grips: [false, true],
        ..Default::default()
    };
    let mut send = |app: &mut App, sample: input::Sample| -> Result<()> {
        time += 16;
        app.tick(time, |server, pointer| {
            pointer.deliver(server, sample, time);
            Ok(())
        })
    };
    send(&mut app, sample)?;
    let held = app.server.registry.desktop.layout.drag;
    assert!(
        matches!(held, Some(layout::Drag::Bar { id: held, .. }) if held == id),
        "{held:?}"
    );
    // The group is held where the laser met it, so it does not jump.
    send(&mut app, sample)?;
    assert!((place(&app)[0][3] - before[0][3]).abs() < 1e-3);
    // A trigger while holding never reaches the client.
    sample.buttons[0] = true;
    send(&mut app, sample)?;
    sample.buttons[0] = false;
    send(&mut app, sample)?;
    // Move it a little to the left, then let go. It goes straight there, and
    // turns but a little so soon.
    sample.poses[1] = Some(geom::Pose(over).translate_local(-0.2, 0., 0.));
    for _ in 0..40 {
        send(&mut app, sample)?
    }
    let after = place(&app);
    assert!(after[0][3] < before[0][3] - 0.1);
    assert!(geom::Pose(before).turn_to(after).1 < 0.06, "it turned");
    sample.grips[1] = false;
    send(&mut app, sample)?;
    assert!(app.server.registry.desktop.layout.drag.is_none());
    for _ in 0..20 {
        send(&mut app, input::Sample::default())?;
        std::thread::sleep(Duration::from_millis(10))
    }
    assert_eq!(popups(&app), 0, "the grip clicked the client");
    // While a plain trigger there does open it.
    let w = &app.server.registry.windows[&id];
    let mut click = input::Sample {
        poses: [
            None,
            Some(aim_pose(
                w,
                g.loc.x as f64 + g.size.w as f64 * 0.8,
                g.loc.y as f64 + g.size.h as f64 * 0.75,
            )),
        ],
        ..Default::default()
    };
    for down in [true, false] {
        click.buttons[0] = down;
        send(&mut app, click)?;
    }
    let start = Instant::now();
    while popups(&app) == 0 && start.elapsed() < Duration::from_secs(3) {
        send(&mut app, click)?;
        std::thread::sleep(Duration::from_millis(10))
    }
    assert_eq!(popups(&app), 1, "a click opens the drop-down");
    // Its taskbar icon minimizes it while it has focus, and brings it back.
    let r = &mut app.server.registry;
    assert_eq!(r.focused(), Some(id));
    let spot = r.desktop.layout.tiles()[0].at;
    ui::shell::click(r, Btn::Entry(0));
    assert!(r.windows[&id].minimized && r.focused().is_none());
    // It leaves the world, freeing its space, collapses into its pill, and
    // the pill flies into the icon and fades there.
    assert!(r.desktop.layout.tiles().is_empty());
    let pill = |app: &App| {
        let frame = &app.server.registry.desktop.frame;
        frame
            .iter()
            .find(|s| s.key == format!("{id}.Pill"))
            .map(|s| (s.pose, s.scale, s.alpha))
    };
    let to_icon = |app: &App| {
        let r = &app.server.registry;
        let (icon, _) = ui::shell::icon_of(&r.desktop, id).unwrap();
        let (pose, scale, _) = pill(app).unwrap();
        let gap: f32 = (0..3).map(|i| (pose[i][3] - icon[i][3]).powi(2)).sum();
        (gap.sqrt(), scale)
    };
    for _ in 0..25 {
        send(&mut app, input::Sample::default())?;
    }
    let r = &app.server.registry;
    let (_, along) = r.desktop.stage.flights[0];
    assert!(along < 0.1 && r.windows[&id].opacity < 0.1, "{along}");
    let (start, _) = to_icon(&app);
    for _ in 0..15 {
        send(&mut app, input::Sample::default())?;
    }
    let (near, scale) = to_icon(&app);
    assert!(near < start * 0.3 && scale < 0.6, "{start} {near} {scale}");
    for _ in 0..40 {
        send(&mut app, input::Sample::default())?;
    }
    // Landed and faded out.
    let r = &app.server.registry;
    assert_eq!(r.desktop.stage.flights[0].1, 1.);
    assert!(r.windows[&id].opacity == 0. && pill(&app).is_none());
    // Back from the icon to where it was, the pill first.
    let r = &mut app.server.registry;
    ui::shell::click(r, Btn::Entry(0));
    assert!(!r.windows[&id].minimized && r.focused() == Some(id));
    assert_eq!(r.desktop.layout.tiles()[0].at, spot);
    for _ in 0..15 {
        send(&mut app, input::Sample::default())?;
    }
    assert!(app.server.registry.windows[&id].opacity < 0.5);
    assert!(pill(&app).unwrap().1 < 1.);
    for _ in 0..60 {
        send(&mut app, input::Sample::default())?;
    }
    let r = &app.server.registry;
    assert!(r.desktop.stage.flights.is_empty() && r.windows[&id].opacity == 1.);
    assert_eq!(pill(&app).unwrap().1, 1.);
    let r = &mut app.server.registry;
    // Out of focus, a click focuses it rather than minimizing it.
    r.command(registry::Command::Focus(None));
    ui::shell::click(r, Btn::Entry(0));
    assert!(!r.windows[&id].minimized && r.focused() == Some(id));
    Ok(())
}
#[test]
#[ignore = "needs Vulkan"]
fn the_clipboard_crosses_to_a_host_desktop_and_back() -> Result<()> {
    use clipboard::{host::Host, stand_in::StandIn};
    use std::io::Read;
    let mut app = headless()?;
    // A private host desktop, never the real one.
    let (host, socket) = StandIn::start()?;
    app.server.clipboard.host = Some(Host::over(socket)?);
    let start = Instant::now();
    let tick = |app: &mut App| {
        app.tick(start.elapsed().as_millis() as _, |_, _| Ok(()))
            .unwrap();
        assert!(start.elapsed() < Duration::from_secs(10), "timed out");
        std::thread::sleep(Duration::from_millis(5))
    };
    // veron copies a picture, as a screenshot does: the host sees it and
    // an app there pastes it.
    let png: Arc<[u8]> = b"\x89PNG not really".as_slice().into();
    app.server.registry.command(registry::Command::Copy(
        [("image/png".to_string(), png.clone())].into(),
    ));
    let formats = loop {
        tick(&mut app);
        if let Ok(f) = host.copied.try_recv() {
            break f;
        }
    };
    assert!(formats.contains(&"image/png".to_string()));
    let pasted = host.paste("image/png");
    let bytes = loop {
        tick(&mut app);
        if let Ok(b) = pasted.try_recv() {
            break b;
        }
    };
    assert_eq!(bytes, *png);
    // An app on the host copies text: a veron client (here XWayland's
    // path) pastes it, read through the bridge on demand.
    host.copy(
        [(
            "text/plain;charset=utf-8".to_string(),
            b"from the host".as_slice().into(),
        )]
        .into(),
    );
    let mut text = String::new();
    for _ in 0..400 {
        tick(&mut app);
        let (mut reader, writer) = std::io::pipe()?;
        app.server
            .x11_paste("text/plain;charset=utf-8".into(), writer.into());
        let reading = std::thread::spawn(move || {
            let mut s = String::new();
            reader.read_to_string(&mut s).map(|_| s)
        });
        while !reading.is_finished() {
            tick(&mut app)
        }
        text = reading.join().unwrap()?;
        if text == "from the host" {
            break;
        }
    }
    assert_eq!(text, "from the host");
    Ok(())
}

/// The whole desktop as each eye sees it: a group of four and a window on
/// its own, the taskbar, the launcher, theater with windows opened in it and
/// one pulled down into it, hands in front of and behind the taskbar, the
/// radial menu at a hand, and the dictation caption with its buttons. Set
/// `VERON_SCENE_DIR` to keep the pictures.
#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn the_world_through_each_eye() -> Result<()> {
    use geom::{Matrix, Pose};
    use layout::{Side, Zone};
    use scene::{
        Prop, View,
        tests::{block, eye, png},
    };
    use ui::shell::{Btn, Panel};
    use vulkan::{Raster, Viewport};
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let name = app.socket.socket_name().unwrap().to_owned();
    let client = || -> Result<_> {
        Ok(scopeguard::guard(
            Command::new("python3")
                .arg("tests/client.py")
                .env("GDK_BACKEND", "wayland")
                .env("WAYLAND_DISPLAY", &name)
                .env_remove("WAYLAND_SOCKET")
                .spawn()?,
            |mut c| {
                let _ = c.kill();
                let _ = c.wait();
            },
        ))
    };
    let mut time = 0;
    // Run until there are `count` windows and `risen` have risen into place.
    let windows = |app: &mut App, time: &mut u32, count: usize, risen: usize| -> Result<Vec<_>> {
        let start = Instant::now();
        loop {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(8), "no windows");
            *time += 16;
            app.tick(*time, |_, _| Ok(()))?;
            let ws = &app.server.registry.windows;
            if ws.len() == count && ws.iter().filter(settled).count() >= risen {
                return Ok(ws.keys().copied().collect());
            }
            std::thread::sleep(Duration::from_millis(5))
        }
    };
    let run = |app: &mut App, time: &mut u32, ms: u32| -> Result<()> {
        for _ in 0..ms / 16 {
            *time += 16;
            app.tick(*time, |_, _| Ok(()))?
        }
        Ok(())
    };
    // Advancing the animation clock does not advance GTK's frame clock.
    // Dispatch until clients have committed the requested sizes.
    let wait_sizes =
        |app: &mut App, time: &mut u32, expected: &[(registry::Id, [i32; 2])]| -> Result<()> {
            let start = Instant::now();
            while let Some((id, size)) = expected.iter().find(|(id, size)| {
                let actual = app.server.registry.windows[id].geometry.size;
                [actual.w, actual.h] != *size
            }) {
                anyhow::ensure!(
                    start.elapsed() < Duration::from_secs(2),
                    "window {id} did not commit {size:?}"
                );
                frame(app, time, input::Sample::default())?;
            }
            Ok(())
        };
    let _clients = (0..5).map(|_| client()).collect::<Result<Vec<_>>>()?;
    let ids = windows(&mut app, &mut time, 5, 5)?;
    // The front window and the one right of it make a group side by side,
    // and the two above them go on top of those: a group of four, with a
    // window on its own to the left.
    let r = &mut app.server.registry;
    let place = |r: &registry::Registry, id| {
        let tiles = r.desktop.layout.tiles();
        Pose(tiles.iter().find(|t| t.id == id).unwrap().at).origin()
    };
    // They open in front, to the right, to the left, and then above.
    let [base, right, left, low, high] = ids[..] else {
        panic!("five windows")
    };
    assert!(place(r, right)[0] > 0.5 && place(r, left)[0] < -0.5);
    assert!(place(r, low)[1] > 0.2 && place(r, high)[1] > 0.2);
    for (id, zone) in [
        (right, Zone(base, Side::Right)),
        (low, Zone(base, Side::Above)),
        (high, Zone(right, Side::Above)),
    ] {
        join(r, id, zone)
    }
    run(&mut app, &mut time, 1500)?;
    let r = &app.server.registry;
    let tile = |id| {
        let tiles = r.desktop.layout.tiles();
        tiles.into_iter().find(|t| t.id == id).unwrap()
    };
    // The place of one window as another sees it.
    let seen = |a, b| Pose(Pose(tile(a).at).within(tile(b).at)).origin();
    assert!(seen(right, base)[0] > 1.1 && seen(high, low)[0] > 1.1);
    assert!(seen(low, base)[1] > 0.7 && seen(high, right)[1] > 0.7);
    // One bar for the group of four.
    let bars = [base, right, low, high].map(|id| tile(id).bar.is_some());
    assert_eq!(bars.iter().filter(|b| **b).count(), 1);
    // The upper two tip down from the lower two, toward the user.
    let tip = |id| Pose(r.windows[&id].transform).axis(2)[1];
    assert!(tip(low) < tip(base) - 0.05 && tip(high) < tip(right) - 0.05);

    let size = [960, 1024];
    let mut viewport = Viewport::new(&Raster::new(&app.backend.gpu, size)?)?;
    let [x, y, z] = geom::CENTER;
    // A head a little behind the middle of the desktop, and its two eyes.
    // `zoom` narrows a headset's lopsided field of view for a closer look.
    let eyes = |pitch: f32, zoom: f32| {
        let head = eye([x, y + 0.1, z + 0.25], 0., pitch);
        [(-0.032, [-1.39, 1.25]), (0.032, [-1.25, 1.39])].map(|(side, [left, right])| View {
            pose: Pose(head).translate_local(side, 0., 0.),
            fov: [left, right, 1.47, -1.46].map(|t| t / zoom),
        })
    };
    let mut look =
        |app: &App, name: &str, views: &[View; 2], props: &[Prop]| -> Result<[Vec<u8>; 2]> {
            let scene = app.backend.world();
            let mut out = [vec![], vec![]];
            for (i, view) in views.iter().enumerate() {
                let beams = scene.beams(scene.aims);
                scene::draw(&mut viewport, view, &scene, 3., props, &beams)?;
                out[i] = viewport.texture.pixels()?;
                assert!(out[i].as_chunks::<4>().0.iter().all(|p| p[3] == 255));
                png(
                    &format!("world-{name}-{}", ["left", "right"][i]),
                    size,
                    &out[i],
                )?
            }
            Ok(out)
        };
    let pixel = |data: &[u8], view: &View, at: [f32; 3]| -> [u8; 3] {
        let [u, v] = view.spot(at);
        let (px, py) = ((u * size[0] as f32) as usize, (v * size[1] as f32) as usize);
        data[(py * size[0] as usize + px) * 4..][..3]
            .try_into()
            .unwrap()
    };
    // Level at the windows, and down at the taskbar.
    look(&app, "windows", &eyes(0., 1.), &[])?;
    let level = eyes(-0.45, 2.5);
    let bare = look(&app, "taskbar", &level, &[])?;

    // A hand in front of the taskbar and one behind it, the near one
    // pointing at the bar's bare glass.
    let r = &app.server.registry;
    let bar = r.desktop.frame.iter().find(|p| p.key == "taskbar").unwrap();
    let (place, width) = (bar.pose, bar.size[0]);
    let hand = |x: f32, z: f32| Pose(place).translate_local(x * width, 0.01, z);
    let (near, far) = (hand(0.3, 0.12), hand(-0.3, -0.1));
    // The near hand faces the way the bar does, so it points straight at it.
    let sample = input::Sample {
        poses: [None, Some(near)],
        ..Default::default()
    };
    time += 16;
    app.tick(time, |server, pointer| {
        pointer.deliver(server, sample, time);
        Ok(())
    })?;
    let beam = app.server.registry.desktop.beams[1].expect("a laser on the bar");
    assert!((beam.1 - 0.12).abs() < 1e-3, "{}", beam.1);
    let mesh = block(&app.backend.gpu);
    let props = [near, far].map(|pose| Prop {
        mesh: mesh.clone(),
        pose,
    });
    let hands = look(&app, "hands", &level, &props)?;
    for (i, view) in level.iter().enumerate() {
        let (front, behind) = (Pose(near).origin(), Pose(far).origin());
        assert_ne!(
            pixel(&hands[i], view, front),
            pixel(&bare[i], view, front),
            "the hand in front of the taskbar is drawn over it"
        );
        assert_eq!(
            pixel(&hands[i], view, behind),
            pixel(&bare[i], view, behind),
            "the hand behind the taskbar is hidden by it"
        );
    }
    time += 16;
    app.tick(time, |server, pointer| {
        pointer.deliver(server, input::Sample::default(), time);
        Ok(())
    })?;

    // The radial menu at a hand held low and to the right, opened with its
    // B and the hand raised to Screenshot, over the dictation caption.
    let head = eye([x, y + 0.1, z + 0.25], 0., -0.3);
    let r = &mut app.server.registry;
    r.desktop.shell.head = Some(head);
    let session = &mut r.desktop.shell.dictation.session;
    session.phase = dictation::Phase::Listening;
    session.heard = "Remember to water the plants before".into();
    run(&mut app, &mut time, 600)?;
    let rest = eye([x + 0.14, y - 0.18, z - 0.1], 0., -0.25);
    let raised = Pose(rest).translate_local(0., 0.08, 0.);
    let radial = registry::Action::Radial as usize;
    for (pose, b) in [(rest, false), (rest, true), (raised, true)] {
        let mut sample = input::Sample {
            poses: [None, Some(pose)],
            ..Default::default()
        };
        sample.radial[1] = b;
        sample.buttons[radial] = b;
        for _ in 0..20 {
            time += 16;
            app.tick(time, |server, pointer| {
                pointer.deliver(server, sample, time);
                Ok(())
            })?
        }
    }
    let menu = |app: &App| {
        let frame = &app.server.registry.desktop.frame;
        frame.iter().find(|p| p.key == "radial").map(|p| p.pose)
    };
    let at = Pose(menu(&app).expect("the radial menu is open")).origin();
    let tip = Pose(rest).origin();
    let gap = (0..3).map(|i| (at[i] - tip[i]).powi(2)).sum::<f32>().sqrt();
    assert!(gap < 0.15, "the menu is at the hand, {gap} m from it");
    // The eyes of that head, a little zoomed in.
    let close = |zoom| eyes(-0.3, zoom);
    // A controller's body is behind its tip, where the block is centered.
    let props = |pose| {
        [Prop {
            mesh: mesh.clone(),
            pose: Pose(pose).translate_local(0., 0., 0.08),
        }]
    };
    look(&app, "radial", &close(1.6), &props(raised))?;
    // Let go of B with the hand in the dead zone: nothing is picked.
    let sample = input::Sample {
        poses: [None, Some(rest)],
        ..Default::default()
    };
    for _ in 0..30 {
        time += 16;
        app.tick(time, |server, pointer| {
            pointer.deliver(server, sample, time);
            Ok(())
        })?
    }
    assert!(menu(&app).is_none());

    // The caption with the laser on its Enter button.
    let caption = |app: &App| {
        let frame = &app.server.registry.desktop.frame;
        let p = frame
            .iter()
            .find(|p| p.key == "caption")
            .expect("a caption");
        (p.pose, p.size)
    };
    let (pose, size) = caption(&app);
    let enter = Pose(pose).translate_local(size[0] / 2. - size[1] / 2., 0., 0.);
    // From below and to the right of it, turned back to aim at it.
    let aimed = Pose(enter).translate_local(0.04, -0.05, 0.25);
    let aimed = Pose(aimed).about(
        Pose(aimed).origin(),
        Pose(aimed).axis(0),
        (0.05f32 / 0.25).atan(),
    );
    let aimed = Pose(aimed).about(
        Pose(aimed).origin(),
        Pose(aimed).axis(1),
        (0.04f32 / 0.25).atan(),
    );
    let sample = input::Sample {
        poses: [None, Some(aimed)],
        ..Default::default()
    };
    for _ in 0..20 {
        time += 16;
        app.tick(time, |server, pointer| {
            pointer.deliver(server, sample, time);
            Ok(())
        })?
    }
    let lit = app.server.registry.desktop.highlights.hover;
    assert!(
        matches!(lit, Some(ui::Lit::Shell(Btn::Caption(_)))),
        "{lit:?}"
    );
    look(&app, "caption", &close(2.2), &props(aimed))?;
    let r = &mut app.server.registry;
    r.desktop.shell.dictation.session = Default::default();

    // A window's resize handle, seen from just in front of its corner:
    // pointed at, held, and pulled out with the new size outlined.
    let id = right;
    let lit = ui::Lit::Chrome(id, chrome::Control::Resize);
    let w = &app.server.registry.windows[&id];
    let plane = w.transform;
    let [gw, gh] = [w.geometry.size.w, w.geometry.size.h].map(|v| v as f32 * geom::M);
    let corner = |x: f32, y: f32| Pose(plane).apply([gw / 2. + x, -gh / 2. - y, 0.]);
    let hand = Pose(plane).apply([gw / 2. - 0.12, -gh / 2. - 0.2, 0.3]);
    let head = pointing(
        Pose(plane).apply([gw / 2. - 0.04, -gh / 2. + 0.06, 0.45]),
        corner(0.04, 0.03),
    );
    let close =
        [(-0.032, [-1.39, 1.25]), (0.032, [-1.25, 1.39])].map(|(side, [left, right])| View {
            pose: Pose(head).translate_local(side, 0., 0.),
            fov: [left, right, 1.47, -1.46].map(|t| t / 2.5),
        });
    let point = |app: &mut App, time: &mut u32, to, trigger, frames| -> Result<Matrix> {
        let mut sample = input::Sample::default();
        let ray = pointing(hand, to);
        sample.poses[1] = Some(ray);
        sample.buttons[0] = trigger;
        for _ in 0..frames {
            frame(app, time, sample)?
        }
        Ok(ray)
    };
    let held = |app: &App| Prop {
        mesh: mesh.clone(),
        pose: app.server.registry.desktop.aims[1].unwrap(),
    };
    point(&mut app, &mut time, corner(0.012, 0.012), false, 25)?;
    let d = &app.server.registry.desktop;
    assert!(d.highlights.shown(lit, d.now) == 1. && d.highlights.amount(lit, d.now) > 0.);
    look(&app, "handle-hover", &close, &[held(&app)])?;
    point(&mut app, &mut time, corner(0.012, 0.012), true, 15)?;
    let d = &app.server.registry.desktop;
    assert_eq!(d.highlights.held(lit, d.now), 1.);
    look(&app, "handle-pressed", &close, &[held(&app)])?;
    for i in 1..=15 {
        let k = i as f32 / 15.;
        point(
            &mut app,
            &mut time,
            corner(0.012 + 0.07 * k, 0.012 + 0.04 * k),
            true,
            1,
        )?;
    }
    let outline = format!("{id}.Outline");
    assert!(
        app.server
            .registry
            .desktop
            .frame
            .iter()
            .any(|s| s.key == outline)
    );
    look(&app, "handle-dragging", &close, &[held(&app)])?;
    point(&mut app, &mut time, corner(0.082, 0.052), false, 2)?;
    point(&mut app, &mut time, corner(-0.5, 0.5), false, 30)?;
    time += 16;
    app.tick(time, |server, pointer| {
        pointer.deliver(server, input::Sample::default(), time);
        Ok(())
    })?;
    run(&mut app, &mut time, 600)?;

    let r = &mut app.server.registry;
    ui::shell::stock(&mut r.desktop, 23);
    ui::shell::click(r, Btn::Open(Panel::Launcher));
    run(&mut app, &mut time, 1200)?;
    assert!(
        app.server
            .registry
            .desktop
            .frame
            .iter()
            .any(|p| p.key == "launcher")
    );
    look(&app, "launcher", &eyes(-0.3, 1.8), &[])?;
    let r = &mut app.server.registry;
    ui::shell::click(r, Btn::Open(Panel::Launcher));
    run(&mut app, &mut time, 600)?;

    // Theater on a window, its menu up, and two windows opened there.
    let r = &mut app.server.registry;
    // The size each window had going in (the handle above resized one).
    let sizes: std::collections::HashMap<_, _> = (r.windows.iter())
        .map(|(id, w)| (*id, [w.geometry.size.w, w.geometry.size.h]))
        .collect();
    let screen = right;
    ui::shell::theater::request(r, screen, true);
    ui::shell::click(r, Btn::Answer(screen, true));
    run(&mut app, &mut time, 2500)?;
    app.server.registry.desktop.shell.theater.menu = true;
    ui::shell::now::tests::stage(&mut app.server.registry.desktop);
    let _more = (0..2).map(|_| client()).collect::<Result<Vec<_>>>()?;
    windows(&mut app, &mut time, 7, 0)?;
    run(&mut app, &mut time, 1500)?;
    assert_eq!(app.server.registry.desktop.shell.theater.mini.len(), 2);
    // One of the upper windows is pulled down beside them, as a taskbar
    // click on its app does. All three lay themselves out small and are
    // shown large above the taskbar.
    let r = &mut app.server.registry;
    let above =
        |r: &registry::Registry, id| r.windows[&id].transform[1][3] - r.desktop.layout.center[1];
    assert!(above(r, low) > 0.);
    ui::shell::theater::pull(r, &[low]);
    run(&mut app, &mut time, 1500)?;
    let r = &app.server.registry;
    let minis: Vec<_> = r.desktop.shell.theater.mini.iter().map(|m| m.id).collect();
    assert_eq!(minis.len(), 3);
    let small: Vec<_> = minis
        .iter()
        .map(|&id| (id, ui::shell::theater::MINI_SIZE))
        .collect();
    wait_sizes(&mut app, &mut time, &small)?;
    let r = &app.server.registry;
    assert_eq!(r.focused(), Some(low));
    for id in minis {
        let w = &r.windows[&id];
        let size = w.geometry.size;
        assert_eq!([size.w, size.h], ui::shell::theater::MINI_SIZE);
        let width = size.w as f32 * geom::M * w.scale;
        assert!(
            (width - ui::shell::theater::MINI_WIDTH).abs() < 1e-3,
            "{width}"
        );
        assert!(above(r, id) < -0.15);
    }
    look(&app, "theater", &eyes(-0.15, 1.3), &[])?;
    // More of what is on the now bar, right over its pill.
    use ui::shell::activity::{Part, tests as activity};
    for (part, name) in [
        (Part::Thread(1), "now-thread"),
        (Part::Call, "now-call"),
        (Part::Player(2), "now-player"),
    ] {
        ui::shell::click(&mut app.server.registry, Btn::Activity(part));
        if matches!(part, Part::Thread(_)) {
            let s = &mut app.server.registry.desktop.shell;
            s.activity.told(activity::reading("Penthouse bedroom"));
            activity::wait(&mut app.server.registry, time)
        }
        run(&mut app, &mut time, 600)?;
        // No small window reaches through it.
        let r = &app.server.registry;
        let panel = ui::shell::activity::draw(&r.desktop, 1.);
        for w in r.windows.values().filter(|w| w.opacity > 0.) {
            let [wide, high] =
                [w.geometry.size.w, w.geometry.size.h].map(|v| v as f32 * geom::M * w.scale);
            for i in 0..81 {
                let [x, y] = [i % 9, i / 9].map(|v| v as f32 / 8. - 0.5);
                let at = Pose(panel.pose).translate_local(x * panel.size[0], y * panel.size[1], 0.);
                let [x, y, out] = Pose(Pose(at).within(w.transform)).origin();
                let over = x.abs() < wide / 2. && y.abs() < high / 2.;
                assert!(!over || out > 0.02, "{name}: {out}")
            }
        }
        look(&app, name, &eyes(-0.55, 1.9), &[])?;
    }
    ui::shell::click(&mut app.server.registry, Btn::Activity(Part::Player(2)));
    run(&mut app, &mut time, 600)?;
    // The button on a small window's pill trades it for the one on the
    // screen, both flying over, and back.
    let r = &app.server.registry;
    let minis = |r: &registry::Registry| -> Vec<_> {
        r.desktop.shell.theater.mini.iter().map(|m| m.id).collect()
    };
    let was = minis(r);
    for (i, picture) in [(0, "swap"), (2, "swap-pulled")] {
        let r = &mut app.server.registry;
        let before = r.windows[&screen].transform;
        ui::shell::click(r, Btn::Swap(was[i]));
        assert_eq!(r.desktop.shell.theater.screen, Some(was[i]));
        assert_eq!(minis(r)[i], screen);
        for id in [screen, was[i]] {
            assert!(r.windows[&id].opacity > 0.99, "it never blinks out")
        }
        let off = Pose(r.windows[&screen].transform).within(before);
        assert!(Pose(off).origin().iter().all(|v| v.abs() < 1e-3));
        run(&mut app, &mut time, 300)?;
        look(&app, picture, &eyes(-0.15, 1.3), &[])?;
        run(&mut app, &mut time, 700)?;
        wait_sizes(
            &mut app,
            &mut time,
            &[
                (screen, ui::shell::theater::MINI_SIZE),
                (was[i], geom::OUTPUT),
            ],
        )?;
        look(&app, &format!("{picture}-after"), &eyes(-0.15, 1.3), &[])?;
        assert_eq!(app.server.registry.focused(), Some(was[i]));
        ui::shell::click(&mut app.server.registry, Btn::Swap(screen));
        run(&mut app, &mut time, 1000)?;
        assert_eq!(minis(&app.server.registry), was);
    }
    let small = was.iter().map(|&id| (id, ui::shell::theater::MINI_SIZE));
    wait_sizes(&mut app, &mut time, &small.collect::<Vec<_>>())?;
    // Its other button puts a small window into the taskbar, and its app's
    // icon has it back. The rest close up, and theater goes on.
    let r = &mut app.server.registry;
    r.command(registry::Command::Focus(Some(was[1])));
    let place = |r: &registry::Registry, id| Pose(r.windows[&id].transform).origin();
    let stood = was.iter().map(|&id| place(r, id)).collect::<Vec<_>>();
    ui::shell::click(r, Btn::Minimize(was[1]));
    assert_eq!(r.focused(), Some(screen));
    run(&mut app, &mut time, 400)?;
    look(&app, "putting-away", &eyes(-0.15, 1.3), &[])?;
    run(&mut app, &mut time, 1000)?;
    look(&app, "put-away", &eyes(-0.15, 1.3), &[])?;
    let r = &mut app.server.registry;
    assert!(r.windows[&was[1]].opacity == 0. && !r.reachable(was[1]));
    assert!(place(r, was[0])[0] > stood[0][0] + 0.2 && place(r, was[2])[0] < stood[2][0] - 0.2);
    ui::shell::theater::pull(r, &[was[1]]);
    run(&mut app, &mut time, 1400)?;
    let r = &mut app.server.registry;
    assert!(r.windows[&was[1]].opacity > 0.99 && r.focused() == Some(was[1]));
    for (&id, stood) in was.iter().zip(stood) {
        let far = Pose(r.windows[&id].transform).origin();
        assert!((0..3).all(|i| (far[i] - stood[i]).abs() < 1e-3));
    }
    // One that is minimized as theater ends is so on the desktop.
    ui::shell::click(r, Btn::Minimize(was[1]));
    run(&mut app, &mut time, 1000)?;
    // Leaving theater, the pulled window flies back to its spot at its
    // own size, and the windows opened in theater find a place there.
    ui::shell::theater::exit(&mut app.server.registry);
    run(&mut app, &mut time, 2500)?;
    let restored: Vec<_> = app
        .server
        .registry
        .windows
        .keys()
        .map(|&id| (id, sizes.get(&id).copied().unwrap_or(layout::DEFAULT)))
        .collect();
    wait_sizes(&mut app, &mut time, &restored)?;
    let r = &mut app.server.registry;
    assert!(r.desktop.shell.theater.mini.is_empty());
    let tiled = |r: &registry::Registry, id| r.desktop.layout.tiles().iter().any(|t| t.id == id);
    assert!(r.windows[&was[1]].minimized && !tiled(r, was[1]));
    r.minimize(was[1], false);
    run(&mut app, &mut time, 1000)?;
    let r = &app.server.registry;
    for id in r.windows.keys() {
        let size = r.windows[id].geometry.size;
        let own = sizes.get(id).copied().unwrap_or(layout::DEFAULT);
        assert_eq!([size.w, size.h], own, "{id}");
        assert!(tiled(r, *id));
    }
    assert!(above(r, low) > 0.);
    assert!((r.windows[&low].scale - 1.).abs() < 1e-3);
    Ok(())
}

/// Pxl's fourth live test, as each eye sees it: a group of three leaning in,
/// windows put at different depths, the taskbar moved on its own, the
/// separate keyboard, the radial menu, and the desktop faced from a pillow.
/// Set `VERON_SCENE_DIR` to keep the pictures.
#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn windows_and_the_taskbar_put_anywhere_through_each_eye() -> Result<()> {
    use geom::Pose;
    use layout::{Side, Zone};
    use scene::{
        View,
        tests::{eye, png},
    };
    use vulkan::{Raster, Viewport};
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _clients = (0..5).map(|_| gtk4(&app)).collect::<Result<Vec<_>>>()?;
    let mut time = 0;
    let start = Instant::now();
    loop {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(8), "no windows");
        frame(&mut app, &mut time, input::Sample::default())?;
        let ws = &app.server.registry.windows;
        if ws.len() == 5 && ws.iter().all(|w| settled(&w)) {
            break;
        }
    }
    let rest = |app: &mut App, time: &mut u32| -> Result<()> {
        for _ in 0..60 {
            frame(app, time, input::Sample::default())?
        }
        Ok(())
    };
    let ids: Vec<_> = app.server.registry.windows.keys().copied().collect();
    let [base, right, left, near, far] = ids[..] else {
        panic!("five windows")
    };
    // The front three become a group, and the other two step out of view.
    let r = &mut app.server.registry;
    for id in [near, far] {
        r.minimize(id, true)
    }
    join(r, right, Zone(base, Side::Right));
    join(r, left, Zone(base, Side::Left));
    r.arrange();
    rest(&mut app, &mut time)?;
    let size = [1440, 1200];
    let mut viewport = Viewport::new(&Raster::new(&app.backend.gpu, size)?)?;
    // The two eyes of a head at the center point, turned and tipped, whose
    // view is `wide` to either side.
    let eyes = |yaw: f32, pitch: f32, wide: f32| {
        let head = eye(geom::CENTER, yaw, pitch);
        [-0.032, 0.032].map(|side| View {
            pose: Pose(head).translate_local(side, 0., 0.),
            fov: [-wide, wide, wide / 1.2, -wide / 1.2],
        })
    };
    let mut look = |app: &App, name: &str, views: &[View]| -> Result<()> {
        let scene = app.backend.world();
        for (view, side) in views.iter().zip(["left", "right"]) {
            let beams = scene.beams(scene.aims);
            scene::draw(&mut viewport, view, &scene, 3., &[], &beams)?;
            let seen = viewport.texture.pixels()?;
            png(&format!("{name}-{side}"), size, &seen)?
        }
        Ok(())
    };
    look(&app, "group-of-three", &eyes(0., -0.17, 1.45))?;
    // From above, where the lean shows: a camera, not a head.
    let mut above = eyes(0., -1.1, 0.8)[0];
    above.pose[1][3] += 1.6;
    above.pose[2][3] += 0.1;
    look(&app, "group-of-three-from-above", &[above])?;
    let seen = |app: &App, id, by| {
        let ws = &app.server.registry.windows;
        Pose(ws[&id].transform).within(ws[&by].transform)
    };
    // The outer two lean in by the same little, and nothing crosses.
    let (a, b) = (seen(&app, right, base), seen(&app, left, base));
    assert!((a[0][2] + b[0][2]).abs() < 1e-3 && a[0][2] < -0.4 && a[0][2] > -0.6);
    assert!((a[0][3] + b[0][3]).abs() < 1e-3 && a[0][3] > 1.1 && a[2][3] > 0.);

    // Apart again and put anywhere: one near on the left and low, one far
    // on the right and high, others where they were let go.
    let r = &mut app.server.registry;
    for id in [near, far] {
        r.minimize(id, false)
    }
    for (id, to, push) in [
        (left, [-1.5, 0.5, -1.7], 0.5),
        (right, [1.25, -0.2, -1.5], 0.3),
        (near, [-0.62, -0.25, -0.9], -0.7),
        (far, [1.9, 1.05, -1.9], 1.4),
        (base, [0.2, 0.25, -1.45], 0.),
    ] {
        put(r, id, to, push)
    }
    r.arrange();
    rest(&mut app, &mut time)?;
    look(&app, "placed-freely", &eyes(0., 0., 1.45))?;
    let out = |id| {
        let at = Pose(app.server.registry.windows[&id].transform).origin();
        (0..3)
            .map(|i| (at[i] - geom::CENTER[i]).powi(2))
            .sum::<f32>()
            .sqrt()
    };
    assert!(
        out(near) < 1.25 && out(far) > 2.4,
        "{} {}",
        out(near),
        out(far)
    );

    // The left hand takes the taskbar by bare glass and carries it up and
    // to the right. Nothing else moves.
    let bar = |app: &App| {
        let frame = &app.server.registry.desktop.frame;
        frame.iter().find(|p| p.key == "taskbar").unwrap().pose
    };
    let windows = |app: &App| -> Vec<_> {
        let ws = app.server.registry.windows.values();
        ws.map(|w| w.transform).collect()
    };
    look(&app, "taskbar-before", &eyes(0.15, -0.45, 1.1))?;
    let (home, before) = (bar(&app), windows(&app));
    let world = app.backend.world().sky.frame;
    let hold = Pose(home).translate_local(-0.06, 0., 0.3);
    let mut sample = input::Sample {
        poses: [Some(hold), None],
        grips: [true, false],
        ..Default::default()
    };
    frame(&mut app, &mut time, sample)?;
    for i in 1..=30 {
        let k = i as f32 / 30.;
        let mut hand = hold;
        hand[0][3] += 0.36 * k;
        hand[1][3] += 0.16 * k;
        sample.poses[0] = Some(hand);
        frame(&mut app, &mut time, sample)?;
        // The bar trails the tip of the laser that holds it, never by much.
        let d = &app.server.registry.desktop;
        let held = Pose(Pose(bar(&app)).translate_local(-0.06, 0., 0.)).origin();
        let (laser, _) = d.beams[0].expect("the hand's laser");
        let tip = Pose(Pose(laser).translate_local(0., 0., -0.3)).origin();
        let off: f32 = (0..3).map(|k| (held[k] - tip[k]).powi(2)).sum();
        assert!(off.sqrt() < 0.12, "{} m from the laser's tip", off.sqrt());
    }
    for _ in 0..30 {
        frame(&mut app, &mut time, sample)?
    }
    look(&app, "taskbar-moved", &eyes(0.15, -0.45, 1.1))?;
    sample.grips[0] = false;
    frame(&mut app, &mut time, sample)?;
    rest(&mut app, &mut time)?;
    let to = bar(&app);
    assert!((to[0][3] - home[0][3] - 0.36).abs() < 0.05);
    assert!((to[1][3] - home[1][3] - 0.16).abs() < 0.05);
    // It came round with the hand, level, to face the user from there.
    assert!(Pose(to).axis(2)[0] < -0.2 && Pose(to).axis(0)[1].abs() < 0.02);
    assert_eq!(windows(&app), before);
    assert_eq!(app.backend.world().sky.frame, world);

    // The radial menu at the right hand, moved down to Keyboard, which
    // comes out under where the taskbar was.
    let head = eye(geom::CENTER, 0., -0.35);
    app.server.registry.desktop.shell.head = Some(head);
    let [x, y, z] = geom::CENTER;
    let hand = eye([x + 0.1, y - 0.25, z - 0.42], 0., -0.2);
    let lowered = Pose(hand).translate_local(0., -0.08, 0.);
    for (pose, b) in [(hand, false), (hand, true), (lowered, true)] {
        let mut sample = input::Sample {
            poses: [None, Some(pose)],
            ..Default::default()
        };
        sample.radial[1] = b;
        sample.buttons[registry::Action::Radial as usize] = b;
        for _ in 0..20 {
            frame(&mut app, &mut time, sample)?
        }
    }
    look(&app, "radial-menu", &eyes(0.1, -0.45, 0.6))?;
    let sample = input::Sample {
        poses: [None, Some(lowered)],
        ..Default::default()
    };
    frame(&mut app, &mut time, sample)?;
    rest(&mut app, &mut time)?;
    let keys = |app: &App| {
        let frame = &app.server.registry.desktop.frame;
        let spec = frame.iter().find(|p| p.key == "keyboard.apart");
        spec.expect("the keyboard").pose
    };
    // Carried by a bare edge to the left, away from the taskbar.
    let from = keys(&app);
    let hold = Pose(from).translate_local(0., 0.17, 0.3);
    for (by, grip) in [(0., false), (0., true), (-0.12, true), (-0.12, false)] {
        let mut hand = hold;
        hand[0][3] += by;
        hand[1][3] -= by;
        let sample = input::Sample {
            poses: [Some(hand), None],
            grips: [grip, false],
            ..Default::default()
        };
        for _ in 0..30 {
            frame(&mut app, &mut time, sample)?
        }
    }
    assert!((keys(&app)[0][3] - from[0][3] + 0.12).abs() < 0.03);
    assert_eq!(bar(&app), to, "the taskbar stayed");
    look(&app, "separate-keyboard", &eyes(0.1, -0.65, 1.))?;

    // Quitting ends every app, so the first press only asks.
    use ui::shell::{Btn, Panel};
    let r = &mut app.server.registry;
    ui::shell::click(r, Btn::Open(Panel::Control));
    ui::shell::click(r, Btn::Quit);
    rest(&mut app, &mut time)?;
    look(&app, "control-panel", &eyes(0.6, -0.3, 0.6))?;
    let r = &mut app.server.registry;
    assert!(!r.desktop.shell.quitting);
    ui::shell::click(r, Btn::Quit);
    assert!(std::mem::take(&mut r.desktop.shell.quitting));
    ui::shell::click(r, Btn::Open(Panel::Control));

    // The window into the real world, on a headset that does not offer it
    // and on one that does.
    ui::shell::click(r, Btn::Passthrough);
    rest(&mut app, &mut time)?;
    look(&app, "passthrough-missing", &eyes(0.4, -0.1, 0.9))?;
    app.server.registry.desktop.shell.porthole.live = true;
    (app.backend).render(&app.server.registry, &app.server.imports)?;
    look(&app, "passthrough", &eyes(0.4, -0.1, 0.9))?;
    ui::shell::click(&mut app.server.registry, Btn::Passthrough);

    // Lying back with the head on a pillow, tipped forward: Face me brings
    // the world round, as it was arranged, with the front window ahead of
    // the resting gaze.
    let pillow = eye([0.1, 0.55, 0.4], 0.2, 0.6);
    let r = &mut app.server.registry;
    let arranged = seen_from(r, base);
    r.desktop.shell.head = Some(pillow);
    ui::shell::click(r, ui::shell::Btn::Recenter);
    rest(&mut app, &mut time)?;
    let lying = [-0.032, 0.032].map(|side| View {
        pose: Pose(pillow).translate_local(side, 0., 0.),
        fov: [-1.45, 1.45, 1.2, -1.2],
    });
    look(&app, "reclined", &lying)?;
    let r = &app.server.registry;
    let window = Pose(r.windows[&base].transform).within(pillow);
    assert!(window[0][3].abs() < 0.5 && window[1][3].abs() < 0.8 && window[2][3] < -1.);
    let (at, facing) = (Pose(window).origin(), Pose(window).axis(2));
    let far = geom::dot(at, at).sqrt();
    assert!(-geom::dot(facing, at) / far > 0.999, "it faces the eyes");
    for (a, b) in arranged.iter().zip(seen_from(r, base)) {
        assert!((0..3).all(|i| (0..4).all(|k| (a[i][k] - b[i][k]).abs() < 1e-3)));
    }
    Ok(())
}
/// The theater's seats are taken on its plan with the laser, and the room is
/// then seen from there. Set `VERON_SCENE_DIR` to keep the pictures.
#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn a_seat_is_taken_on_the_plan() -> Result<()> {
    use environment::World;
    use geom::Pose;
    use scene::{
        View,
        tests::{eye, png},
    };
    use ui::{
        Action,
        shell::{Btn, Panel},
    };
    use vulkan::{Raster, Viewport};
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _client = gtk4(&app)?;
    let mut time = 0;
    let start = Instant::now();
    while !(app.server.registry.windows.iter()).any(|w| settled(&w)) {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(8), "no window");
        frame(&mut app, &mut time, input::Sample::default())?
    }
    let rest = |app: &mut App, time: &mut u32| -> Result<()> {
        for _ in 0..150 {
            frame(app, time, input::Sample::default())?
        }
        Ok(())
    };
    let r = &mut app.server.registry;
    let id = *r.windows.keys().next().unwrap();
    // Lying back a little and turned aside: the room leans with the world.
    r.desktop.shell.head = Some(eye([0.1, 1., 0.2], 0.3, 0.));
    ui::shell::click(r, Btn::Recenter);
    ui::shell::theater::request(r, id, true);
    ui::shell::click(r, Btn::Answer(id, true));
    rest(&mut app, &mut time)?;
    // The panel is called up and put away with the same button.
    let toggle = |app: &mut App, time: &mut u32, up: bool| -> Result<()> {
        let r = &mut app.server.registry;
        r.desktop.shell.theater.menu = up;
        ui::shell::click(r, Btn::Open(Panel::Theater));
        ui::shell::click(r, Btn::Side(ui::shell::theater::Side::Seats));
        rest(app, time)
    };
    toggle(&mut app, &mut time, true)?;

    let plan = World::Cinema.plan();
    let size = [1600, 1200];
    let mut viewport = Viewport::new(&Raster::new(&app.backend.gpu, size)?)?;
    let mut look = |app: &App, name: &str, pitch: f32, wide: f32| -> Result<()> {
        let scene = app.backend.world();
        let head = Pose(scene.sky.frame).then(eye([0.; 3], 0., pitch));
        let view = View {
            pose: head,
            fov: [-wide, wide, wide * 0.75, -wide * 0.75],
        };
        scene::draw(&mut viewport, &view, &scene, 3., &[], &[])?;
        png(name, size, &viewport.texture.pixels()?)
    };
    look(&app, "seat-plan", -0.25, 0.75)?;
    for (row, number, name) in [
        ('G', 2, "seat-g2"),
        ('A', 10, "seat-a10"),
        ('F', 6, "seat-f6"),
    ] {
        let seat = (plan.seats.iter())
            .position(|s| (s.row, s.number) == (row, number))
            .unwrap();
        // Point at the seat on the panel, and press the trigger.
        let d = &app.server.registry.desktop;
        let panel = (d.frame.iter()).find(|p| p.key == "theater").unwrap();
        let region = (panel.regions.iter())
            .find(|g| matches!(g.action, Action::Shell(Btn::Seat(i)) if i == seat))
            .expect("the seat can be pressed");
        let [x, y, w, h] = region.rect;
        let at = Pose(panel.pose).translate_local(
            (x + w / 2. - 0.5) * panel.size[0],
            (0.5 - y - h / 2.) * panel.size[1],
            0.,
        );
        let hand = Pose(d.layout.frame()).apply([0.15, -0.5, -0.15]);
        let mut sample = input::Sample {
            poses: [None, Some(pointing(hand, Pose(at).origin()))],
            ..Default::default()
        };
        frame(&mut app, &mut time, sample)?;
        sample.buttons[0] = true;
        frame(&mut app, &mut time, sample)?;
        sample.buttons[0] = false;
        // It goes dark before the room is swapped, and light after.
        let mut dark = 0f32;
        for _ in 0..30 {
            frame(&mut app, &mut time, sample)?;
            dark = dark.max(app.backend.world().sky.room.unwrap().blink)
        }
        assert!(dark > 0.7, "{dark}");
        let sky = app.backend.world().sky;
        let room = sky.room.unwrap();
        assert_eq!(room.blink, 0.);
        // The viewer's eyes are where that seat's are, facing the way it
        // does, and the picture hangs where the room has its screen.
        let eyes = Pose(Pose(sky.frame).within(room.frame)).squared();
        for (i, want) in plan.seats[seat].eye.into_iter().enumerate() {
            assert!((eyes[i][3] - want).abs() < 1e-3, "{eyes:?}");
            assert!((eyes[i][i] - 1.).abs() < 1e-4)
        }
        let picture = Pose(app.server.registry.windows[&id].transform).within(room.frame);
        let screen = room.screen();
        for (got, want) in Pose(picture).origin().into_iter().zip(screen.center) {
            assert!((got - want).abs() < 1e-3, "{picture:?}")
        }
        if number == 2 {
            look(&app, "seat-plan-g2", -0.25, 0.75)?
        }
        toggle(&mut app, &mut time, false)?;
        look(&app, name, 0., 1.5)?;
        toggle(&mut app, &mut time, true)?
    }
    Ok(())
}

#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn a_reclining_viewer_can_use_the_panel_and_click_the_picture() -> Result<()> {
    use environment::World;
    use geom::Pose;
    use scene::tests::eye;
    use ui::shell::{Btn, Panel};

    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _client = gtk4(&app)?;
    let mut time = 0;
    let id = first_window(&mut app, &mut time)?;
    let r = &mut app.server.registry;
    ui::shell::theater::request(r, id, true);
    ui::shell::click(r, Btn::Answer(id, true));
    r.desktop.shell.theater.menu = true;
    ui::shell::click(r, Btn::Open(Panel::Theater));
    // Face me from a pillow. The screen, panel and seated viewpoint
    // must agree even when the viewer is almost looking straight up.
    let head = eye([0.24, 0.83, -0.31], -0.62, 1.3);
    r.desktop.shell.head = Some(head);
    let place = World::Penthouse;
    ui::shell::click(r, Btn::Scene(ui::shell::theater::Scene::Room(place)));
    let bed = |seat: &usize| place.plan().parts[place.plan().seats[*seat].part].bed();
    ui::shell::click(r, Btn::Seat((0..9).find(bed).unwrap()));
    ui::shell::click(r, Btn::Recenter);
    for _ in 0..150 {
        frame(&mut app, &mut time, input::Sample::default())?;
    }
    let panel = app
        .server
        .registry
        .desktop
        .frame
        .iter()
        .find(|p| p.key == "theater")
        .unwrap();
    let [x, y, z] = Pose(Pose(panel.pose).within(head)).origin();
    assert!(z < 0. && x.abs() < 0.01 && y.abs() < -z);
    let r = &mut app.server.registry;
    r.desktop.shell.theater.menu = false;
    ui::shell::click(r, Btn::Open(Panel::Theater));
    for _ in 0..45 {
        frame(&mut app, &mut time, input::Sample::default())?;
    }
    let r = &app.server.registry;
    let picture = r.windows[&id].placement();
    let relative = Pose(Pose(picture.pose).within(head));
    assert!(relative.axis(1)[1] > 0.999);
    let hand = Pose(head).apply([0.21, -0.32, -0.28]);
    let mut sample = input::Sample {
        poses: [None, Some(pointing(hand, Pose(picture.pose).origin()))],
        ..Default::default()
    };
    // The picture is only to be watched until the taskbar is there.
    for taskbar in [false, true] {
        app.server.registry.desktop.shell.theater.menu = taskbar;
        for down in [false, true, false] {
            sample.buttons[0] = down;
            frame(&mut app, &mut time, sample)?;
            assert_eq!(app.server.hit.map(|h| h.0), taskbar.then_some(id));
            let laser = app.server.registry.desktop.beams[1];
            assert_eq!(laser.is_some(), taskbar);
        }
    }
    // While a panel is open the app behind it feels nothing, though the laser
    // is on it. A press there only closes the panel; let go, the app has the
    // pointer again.
    let top = Pose(picture.pose).translate_local(0., picture.size[1] * 0.45, 0.);
    sample.poses[1] = Some(pointing(hand, Pose(top).origin()));
    ui::shell::click(&mut app.server.registry, Btn::Open(Panel::Control));
    for down in [false, false, true, true, false] {
        sample.buttons[0] = down;
        frame(&mut app, &mut time, sample)?;
        assert!(app.server.hit.is_none())
    }
    assert!(!app.server.registry.desktop.shell.holds());
    frame(&mut app, &mut time, sample)?;
    assert_eq!(app.server.hit.map(|h| h.0), Some(id));
    Ok(())
}
/// An app asks for a screen to show in a call. The user picks a window with
/// the laser, and the app is shown it even while it is minimized. With
/// `VERON_SHARE_BUS`, a real app is waited for on the session bus.
#[test]
#[ignore = "needs Vulkan, PipeWire, PyGObject and GTK4"]
fn a_window_is_picked_for_an_app_and_shared() -> Result<()> {
    use geom::Pose;
    use ui::{
        Action,
        shell::{Btn, Panel},
    };
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let real = std::env::var_os("VERON_SHARE_BUS").is_some();
    if real {
        let name = app.socket.socket_name().unwrap();
        println!("WAYLAND_DISPLAY={}", name.to_string_lossy());
        app.server.registry.desktop.shell.services =
            Some(ui::shell::services::Services::start(name, None)?);
    }
    let mut clients = vec![];
    for _ in 0..3 {
        clients.push(gtk4(&app)?)
    }
    let mut time = 0;
    let start = Instant::now();
    while app.server.registry.windows.iter().filter(settled).count() < 3 {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(8), "no windows");
        frame(&mut app, &mut time, input::Sample::default())?
    }
    let ids: Vec<_> = app.server.registry.windows.keys().copied().collect();
    app.server.registry.minimize(ids[2], true);
    if !real {
        let ask = serde_json::json!({"id": 7, "pid": std::process::id(), "what": null, "view": true, "windows": true});
        let share = &mut app.server.registry.desktop.shell.share;
        share.ask(serde_json::from_value(ask)?)
    }
    // The panel comes, and has a live picture of each.
    let start = Instant::now();
    let up = |app: &App| {
        app.server
            .registry
            .desktop
            .frame
            .iter()
            .any(|p| p.key == Panel::Share.key())
    };
    while !up(&app) {
        let patience = if real { 20 } else { 1 };
        anyhow::ensure!(start.elapsed() < Duration::from_secs(patience), "no panel");
        frame(&mut app, &mut time, input::Sample::default())?;
        std::thread::sleep(Duration::from_millis(5))
    }
    for _ in 0..60 {
        frame(&mut app, &mut time, input::Sample::default())?;
    }
    let previews = ui::shell::share::previews(&app.server.registry);
    assert_eq!(previews.iter().map(|p| p.0).collect::<Vec<_>>(), ids);
    let look = |app: &App, name: &str| -> Result<()> {
        use scene::{
            View,
            tests::{eye, png},
        };
        use vulkan::{Raster, Viewport};
        let size = [1400, 750];
        let mut viewport = Viewport::new(&Raster::new(&app.backend.gpu, size)?)?;
        let view = View {
            pose: Pose(app.server.registry.desktop.layout.frame()).then(eye([0.; 3], 0., -0.3)),
            fov: [-1.12, 1.12, 0.6, -0.6],
        };
        scene::draw(&mut viewport, &view, &app.backend.world(), 3., &[], &[])?;
        png(name, size, &viewport.texture.pixels()?)
    };
    look(&app, "share-picker")?;
    // Pick the minimized one.
    let d = &app.server.registry.desktop;
    let card = previews[2].1;
    let hand = Pose(d.layout.frame()).apply([0.15, -0.5, -0.15]);
    let mut sample = input::Sample {
        poses: [None, Some(pointing(hand, Pose(card.pose).origin()))],
        ..Default::default()
    };
    for down in [false, true, false] {
        sample.buttons[0] = down;
        frame(&mut app, &mut time, sample)?
    }
    let shares = &app.server.registry.desktop.shell.share.shares;
    assert_eq!(
        shares.iter().map(|s| s.what).collect::<Vec<_>>(),
        [ui::shell::share::What::Window(ids[2])]
    );
    let id = shares[0].id;
    let start = Instant::now();
    while app
        .server
        .registry
        .desktop
        .shell
        .share
        .shown()
        .next()
        .is_none()
    {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(5), "never shared");
        frame(&mut app, &mut time, input::Sample::default())?;
        std::thread::sleep(Duration::from_millis(5))
    }
    let start = Instant::now();
    while real && !app.server.registry.desktop.shell.share.shares.is_empty() {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(20),
            "the app never leaves"
        );
        frame(&mut app, &mut time, input::Sample::default())?;
        std::thread::sleep(Duration::from_millis(5))
    }
    if real {
        return Ok(());
    }
    for _ in 0..60 {
        frame(&mut app, &mut time, input::Sample::default())?;
    }
    let r = &app.server.registry;
    assert!(!up(&app) && r.windows[&ids[2]].minimized);
    assert!(!r.windows[&ids[2]].visible() && r.drawn(ids[2]));
    // The now bar says so, and has the button that ends it.
    let stop = (r.desktop.frame.iter().flat_map(|p| &p.regions))
        .any(|g| matches!(g.action, Action::Shell(Btn::Unshare(i)) if i == id));
    assert!(stop);
    ui::shell::click(&mut app.server.registry, Btn::Unshare(id));
    frame(&mut app, &mut time, input::Sample::default())?;
    assert!(!app.server.registry.drawn(ids[2]));
    assert!(app.backend.told().is_empty());
    // For a screen it is only let, and gets the whole view.
    let ask = serde_json::json!({"id": 8, "pid": std::process::id(), "what": null, "view": true, "windows": false});
    let share = &mut app.server.registry.desktop.shell.share;
    share.ask(serde_json::from_value(ask)?);
    for _ in 0..60 {
        frame(&mut app, &mut time, input::Sample::default())?;
    }
    look(&app, "share-question")?;
    let view = ui::shell::share::What::View;
    ui::shell::click(&mut app.server.registry, Btn::Pick(view));
    let start = Instant::now();
    let shown = |app: &App| app.server.registry.desktop.shell.share.shown().count();
    while shown(&app) == 0 {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(5), "never shared");
        frame(&mut app, &mut time, input::Sample::default())?;
        std::thread::sleep(Duration::from_millis(5))
    }
    for _ in 0..60 {
        frame(&mut app, &mut time, input::Sample::default())?;
    }
    look(&app, "share-view")?;
    Ok(())
}
/// Every window as one of them sees it.
fn seen_from(r: &registry::Registry, id: registry::Id) -> Vec<registry::Matrix> {
    let from = r.windows[&id].transform;
    (r.windows.values())
        .map(|w| geom::Pose(w.transform).within(from))
        .collect()
}
/// A hand at the middle of the world pointing at `to` in its frame.
fn toward(r: &registry::Registry, to: [f32; 3]) -> (registry::Matrix, f32) {
    let l = &r.desktop.layout;
    (l.room(pointing([0.; 3], to)), geom::dot(to, to).sqrt())
}
fn standing(r: &registry::Registry, id: registry::Id) -> [f32; 3] {
    let tiles = r.desktop.layout.tiles();
    geom::Pose(tiles.iter().find(|t| t.id == id).unwrap().at).origin()
}
/// Take window `id` by its pill and drop it on `zone`.
fn join(r: &mut registry::Registry, id: registry::Id, zone: layout::Zone) {
    let (ray, length) = toward(r, standing(r, id));
    let l = &mut r.desktop.layout;
    l.pickup(id, false, ray, length);
    assert!(l.zones().iter().any(|z| z.0 == zone));
    l.motion(ray, 0., 9., Some((zone, 1.)));
    l.release();
    r.arrange()
}
/// Take window `id` by its pill, push it `push` meters away, and let go of
/// it with the laser at `to`.
fn put(r: &mut registry::Registry, id: registry::Id, to: [f32; 3], push: f32) {
    let (ray, length) = toward(r, standing(r, id));
    let (over, _) = toward(r, to);
    let l = &mut r.desktop.layout;
    l.pickup(id, false, ray, length);
    l.motion(ray, push, 9., None);
    l.motion(over, 0., 9., None);
    l.release();
    r.arrange()
}
/// A hand at `from` pointing its laser at `to`.
fn pointing(from: [f32; 3], to: [f32; 3]) -> registry::Matrix {
    let d: [f32; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let length = geom::dot(d, d).sqrt();
    geom::Pose::aimed(from, d[0].atan2(-d[2]), (d[1] / length).asin())
}
/// One frame of input from the hands in `sample`.
fn frame(app: &mut App, time: &mut u32, sample: input::Sample) -> Result<()> {
    *time += 16;
    let t = *time;
    app.tick(t, |server, pointer| {
        pointer.deliver(server, sample, t);
        Ok(())
    })?;
    std::thread::sleep(Duration::from_millis(4));
    Ok(())
}
/// We are on theater's panel in our avatar, and in the Dressing Room behind it
/// all there is to wear has its picture. `VERON_AVATARS` is a folder of avatars
/// to have there.
#[test]
#[ignore = "needs Vulkan"]
fn we_dress_in_the_dressing_room() -> Result<()> {
    use geom::Pose;
    use ui::shell::{Btn, Panel, click, dressing::Act};
    let mut app = headless()?;
    let dir = std::env::temp_dir().join(format!("veron-dressing-{}", std::process::id()));
    let dir = scopeguard::guard(dir, |dir| {
        let _ = std::fs::remove_dir_all(dir);
    });
    let avatars = std::env::var_os("VERON_AVATARS").map_or(dir.join("avatars"), Into::into);
    let shell = &mut app.server.registry.desktop.shell;
    shell.gpu = Some(app.backend.gpu.clone());
    shell.dressing.closet.load(dir.join("avatar.json"), avatars);
    shell.dressing.album.dir = Some(dir.join("pictures"));
    shell.theater.begin(0., 0);
    shell.theater.menu = true;
    let mut time = 0;
    let mut wait = |app: &mut App, frames: usize| -> Result<()> {
        for _ in 0..frames {
            frame(app, &mut time, input::Sample::default())?;
        }
        Ok(())
    };
    let look = |app: &App, name: &str| -> Result<()> {
        use scene::tests::{eye, png};
        let size = [1500, 900];
        let raster = vulkan::Raster::new(&app.backend.gpu, size)?;
        let mut viewport = vulkan::Viewport::new(&raster)?;
        let view = scene::View {
            pose: Pose(app.server.registry.desktop.layout.frame()).then(eye([0.; 3], 0., -0.3)),
            fov: [-0.75, 0.75, 0.45, -0.45],
        };
        scene::draw(&mut viewport, &view, &app.backend.world(), 3., &[], &[])?;
        png(name, size, &viewport.texture.pixels()?)
    };
    wait(&mut app, 130)?;
    click(&mut app.server.registry, Btn::Open(Panel::Theater));
    wait(&mut app, 200)?;
    let mirrors = |app: &App| ui::shell::dressing::mirrors(&app.server.registry.desktop).len();
    assert_eq!(mirrors(&app), 1);
    look(&app, "own-card")?;
    let there = app
        .server
        .registry
        .desktop
        .shell
        .dressing
        .closet
        .avatars
        .len();
    click(&mut app.server.registry, Btn::Dress(Act::Avatar(there - 1)));
    click(&mut app.server.registry, Btn::Open(Panel::Dressing));
    wait(&mut app, 700)?;
    assert_eq!(mirrors(&app), 1);
    assert!(ui::shell::dressing::subject(&app.server.registry.desktop).is_some());
    look(&app, "dressing-room")?;
    let pictures = std::fs::read_dir(dir.join("pictures"))?.count();
    assert!(pictures >= there, "{pictures} pictures of {there} avatars");
    if std::env::var_os("VERON_AVATARS").is_some() {
        // An outfit is gone into and put on whole, and then says how much of
        // it is worn.
        click(&mut app.server.registry, Btn::Dress(Act::Outfit(0)));
        wait(&mut app, 100)?;
        look(&app, "dressing-room-outfit")?;
        click(&mut app.server.registry, Btn::Dress(Act::Wear));
        wait(&mut app, 100)?;
        look(&app, "dressing-room-worn")?;
        click(&mut app.server.registry, Btn::Dress(Act::Back));
        for i in 0..32 {
            let now = app.server.registry.desktop.now + i as f32 / 90.;
            let dressing = &mut app.server.registry.desktop.shell.dressing;
            dressing.stick(now, [0., 1.]);
        }
        wait(&mut app, 200)?;
        look(&app, "dressing-room-counted")?;
        click(&mut app.server.registry, Btn::Dress(Act::Item(1)));
        click(&mut app.server.registry, Btn::Dress(Act::Expression(0)));
        for i in 0..90 {
            let now = app.server.registry.desktop.now + i as f32 / 90.;
            let dressing = &mut app.server.registry.desktop.shell.dressing;
            dressing.stick(now, [0., 1.]);
        }
        wait(&mut app, 200)?;
        look(&app, "dressing-room-dressed")?
    }
    Ok(())
}
/// A folder that is gone after the test.
fn pictures() -> impl std::ops::Deref<Target = std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("veron-pictures-{}", std::process::id()));
    scopeguard::guard(dir, |dir| {
        let _ = std::fs::remove_dir_all(dir);
    })
}
/// Have them be seen, wearing the last of the avatars in VERON_AVATARS if
/// that is set. Pictures of them go into `pictures`.
fn dress(app: &mut App, pictures: &std::path::Path) -> Result<()> {
    use ui::shell::{Btn, click, dressing::Act};
    let shell = &mut app.server.registry.desktop.shell;
    shell.gpu = Some(app.backend.gpu.clone());
    shell.dressing.album.dir = Some(pictures.into());
    let Some(avatars) = std::env::var_os("VERON_AVATARS") else {
        return Ok(());
    };
    let worn = std::env::temp_dir().join(format!("veron-worn-{}.json", std::process::id()));
    let worn = scopeguard::guard(worn, |at| {
        let _ = std::fs::remove_file(at);
    });
    shell.dressing.closet.load(worn.clone(), avatars.into());
    let start = Instant::now();
    while shell.dressing.closet.avatars.len() < 2 {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(20), "no avatars");
        std::thread::sleep(Duration::from_millis(10));
        shell.dressing.closet.update()
    }
    let last = shell.dressing.closet.avatars.len() - 1;
    click(&mut app.server.registry, Btn::Dress(Act::Avatar(last)));
    Ok(())
}
/// Run until the first window has risen into place and its chrome has
/// come in.
fn first_window(app: &mut App, time: &mut u32) -> Result<registry::Id> {
    let start = Instant::now();
    loop {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(8), "no window");
        frame(app, time, input::Sample::default())?;
        if let Some((&id, _)) = app
            .server
            .registry
            .windows
            .first_key_value()
            .filter(settled)
        {
            for _ in 0..60 {
                frame(app, time, input::Sample::default())?
            }
            return Ok(id);
        }
    }
}
fn gtk4(
    app: &App,
) -> Result<scopeguard::ScopeGuard<std::process::Child, impl FnOnce(std::process::Child) + use<>>> {
    Ok(scopeguard::guard(
        Command::new("python3")
            .arg("tests/client.py")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    ))
}
/// Configures sent to a Wayland window and not yet answered with a frame.
fn in_flight(w: &registry::Window) -> usize {
    use smithay::wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData};
    with_states(&w.surface, |s| {
        s.data_map.get::<XdgToplevelSurfaceData>().map_or(0, |d| {
            let d = d.lock().unwrap();
            d.pending_configures().len() + usize::from(d.current_serial != d.configure_serial)
        })
    })
}
/// Point at window `id`'s resize handle, take hold of it with the trigger,
/// pull it `by` meters right and down and let go, checking what the handle
/// shows on the way. Returns the size let go at, once the client is there.
fn drag_handle(app: &mut App, time: &mut u32, id: registry::Id, by: [f32; 2]) -> Result<[i32; 2]> {
    use geom::Pose;
    let lit = ui::Lit::Chrome(id, chrome::Control::Resize);
    let w = &app.server.registry.windows[&id];
    let start = [w.geometry.size.w, w.geometry.size.h];
    let [gw, gh] = start.map(|v| v as f32 * geom::M);
    let plane = w.transform;
    // 1 cm out from the corner both ways, on the handle.
    let on = |[x, y]: [f32; 2]| Pose(plane).apply([gw / 2. + 0.01 + x, -gh / 2. - 0.01 - y, 0.]);
    let hand = Pose(plane).apply([gw / 2. - 0.1, -gh / 2. - 0.25, 0.45]);
    let mut sample = input::Sample::default();
    sample.poses[1] = Some(pointing(hand, on([0.; 2])));
    for _ in 0..25 {
        frame(app, time, sample)?
    }
    let d = &app.server.registry.desktop;
    assert_eq!(
        d.highlights.shown(lit, d.now),
        1.,
        "pointed at, the handle is in"
    );
    assert!(d.highlights.amount(lit, d.now) > 0., "and lit");
    sample.buttons[0] = true;
    frame(app, time, sample)?;
    assert!(matches!(
        app.server.registry.desktop.layout.drag,
        Some(layout::Drag::Resize { .. })
    ));
    let mut live = false;
    let steps = 40;
    for i in 1..=steps {
        let k = i as f32 / steps as f32;
        sample.poses[1] = Some(pointing(hand, on(by.map(|v| v * k))));
        frame(app, time, sample)?;
        let r = &app.server.registry;
        let w = &r.windows[&id];
        assert!(in_flight(w) <= 1, "one size at a time while the hand moves");
        if i > 10 {
            assert_eq!(r.desktop.highlights.held(lit, r.desktop.now), 1., "held in");
        }
        let outline = chrome::parts(r)
            .into_iter()
            .find(|p| p.kind == chrome::Kind::Outline && p.tile.id == id);
        assert!(outline.is_some(), "the new size is previewed");
        live |= [w.geometry.size.w, w.geometry.size.h] != start;
    }
    // The steadied laser catches up with the hand once it stops.
    for _ in 0..20 {
        frame(app, time, sample)?
    }
    let Some(layout::Drag::Resize { want, .. }) = app.server.registry.desktop.layout.drag else {
        anyhow::bail!("the handle let go early")
    };
    // The corner follows the laser while the window grows about its center.
    for i in 0..2 {
        let expected = start[i] as f32 + 2. * by[i] / geom::M;
        assert!(
            (want[i] as f32 - expected).abs() <= 3.,
            "{want:?} {expected}"
        );
    }
    assert!(live, "the client resizes while the handle is held");
    sample.buttons[0] = false;
    frame(app, time, sample)?;
    assert!(app.server.registry.desktop.layout.drag.is_none());
    let deadline = Instant::now();
    loop {
        let w = &app.server.registry.windows[&id];
        if [w.geometry.size.w, w.geometry.size.h] == want {
            return Ok(want);
        }
        anyhow::ensure!(
            deadline.elapsed() < Duration::from_secs(5),
            "the client stayed at {:?}, not {want:?}",
            w.geometry.size
        );
        frame(app, time, input::Sample::default())?
    }
}

#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn the_resize_handle_stays_off_the_window() -> Result<()> {
    use geom::Pose;
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _child = gtk4(&app)?;
    let mut time = 0;
    let id = first_window(&mut app, &mut time)?;
    let w = &app.server.registry.windows[&id];
    let [gw, gh] = [w.geometry.size.w, w.geometry.size.h].map(|v| v as f32 * geom::M);
    let plane = w.transform;
    let at = |x: f32, y: f32| Pose(plane).apply([gw / 2. + x, -gh / 2. + y, 0.]);
    let hand = Pose(plane).apply([gw / 2. - 0.2, -gh / 2. - 0.2, 0.5]);
    // Everywhere round the corner, the handle is pressed only off the
    // window: right of its right edge or below its bottom edge.
    let mut handle = 0;
    let span = (-24..=24).map(|i| i as f32 * 0.005);
    for x in span.clone() {
        for y in span.clone() {
            let touch = ui::touch(&app.server.registry.desktop.frame, pointing(hand, at(x, y)));
            if let Some(ui::Action::Chrome(_, chrome::Control::Resize)) =
                touch.and_then(|t| t.action)
            {
                assert!(x > 0. || y < 0., "the handle covers the window at {x}, {y}");
                handle += 1
            }
        }
    }
    assert!(handle > 100, "the handle is there to press ({handle})");
    // A press in the window's very corner reaches the client: its drop
    // down opens, and the handle, near the laser, only shows itself.
    let lit = ui::Lit::Chrome(id, chrome::Control::Resize);
    let px = geom::M * 2.;
    let mut sample = input::Sample::default();
    sample.poses[1] = Some(pointing(hand, at(-px, px)));
    for _ in 0..20 {
        frame(&mut app, &mut time, sample)?
    }
    let d = &app.server.registry.desktop;
    assert_eq!(d.highlights.shown(lit, d.now), 1.);
    assert_eq!(d.highlights.amount(lit, d.now), 0.);
    for down in [true, true, false] {
        sample.buttons[0] = down;
        frame(&mut app, &mut time, sample)?;
        assert!(app.server.registry.desktop.layout.drag.is_none());
    }
    let opened = Instant::now();
    loop {
        let w = &app.server.registry.windows[&id];
        if PopupManager::popups_for_surface(&w.surface)
            .next()
            .is_some()
        {
            break;
        }
        anyhow::ensure!(
            opened.elapsed() < Duration::from_secs(3),
            "the press in the corner did not reach the client"
        );
        frame(&mut app, &mut time, sample)?
    }
    // Pointed away, it fades out again.
    sample.poses[1] = Some(pointing(hand, at(-0.4, 0.4)));
    for _ in 0..30 {
        frame(&mut app, &mut time, sample)?
    }
    let d = &app.server.registry.desktop;
    assert_eq!(d.highlights.shown(lit, d.now), 0.);
    Ok(())
}

#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn the_resize_handle_resizes_a_wayland_client() -> Result<()> {
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _child = gtk4(&app)?;
    let mut time = 0;
    let id = first_window(&mut app, &mut time)?;
    let grown = drag_handle(&mut app, &mut time, id, [0.1, 0.06])?;
    assert!(grown[0] > layout::DEFAULT[0] && grown[1] > layout::DEFAULT[1]);
    let shrunk = drag_handle(&mut app, &mut time, id, [-0.2, -0.1])?;
    assert!(shrunk[0] < layout::DEFAULT[0] && shrunk[1] < layout::DEFAULT[1]);
    Ok(())
}

#[test]
#[ignore = "needs Vulkan, Xwayland, PyGObject and GTK3"]
fn the_resize_handle_resizes_an_x11_client() -> Result<()> {
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let xdisplay = app.x11()?;
    let start = Instant::now();
    while app.server.wm.is_none() && start.elapsed() < Duration::from_secs(5) {
        app.tick(0, |_, _| Ok(()))?;
    }
    anyhow::ensure!(app.server.wm.is_some(), "XWayland did not become ready");
    let _child = scopeguard::guard(
        Command::new("python3")
            .arg("tests/x11_menu.py")
            .env("GDK_BACKEND", "x11")
            .env("DISPLAY", &xdisplay)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .stdout(std::process::Stdio::null())
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let mut time = 0;
    let id = first_window(&mut app, &mut time)?;
    assert!(
        app.server.registry.windows[&id]
            .shell
            .x11_surface()
            .is_some()
    );
    let grown = drag_handle(&mut app, &mut time, id, [0.1, 0.06])?;
    assert!(grown[0] > layout::DEFAULT[0] && grown[1] > layout::DEFAULT[1]);
    let shrunk = drag_handle(&mut app, &mut time, id, [-0.2, -0.1])?;
    assert!(shrunk[0] < layout::DEFAULT[0] && shrunk[1] < layout::DEFAULT[1]);
    Ok(())
}

/// The headset goes and comes back in each of the ways it does, and an app
/// stays open and answers through all of it.
#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn apps_outlive_the_headset() -> Result<()> {
    use std::sync::atomic::Ordering::SeqCst;
    use vr::{
        headset::Pace,
        stand_in::{LIBRARY, SEEN, steam},
    };
    let pace = Pace {
        retry: Duration::from_millis(20),
        settle: Duration::from_millis(200),
        patience: Duration::from_secs(20),
    };
    let mut app = App::new(Some(|gpu| Headset::new(LIBRARY, gpu, pace)))?;
    app.server.initial_size = Some(layout::DEFAULT);
    let mut client = gtk4(&app)?;
    let mut time = 0;
    /// Frames of the real loop until `done`, within the five seconds that
    /// SteamVR gives an application to leave.
    fn until(app: &mut App, time: &mut u32, what: &str, done: impl Fn(&App) -> bool) -> Result<()> {
        let start = Instant::now();
        while !done(app) {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(5), "never {what}");
            *time += 16;
            app.frame(*time)?;
            std::thread::sleep(Duration::from_millis(4))
        }
        Ok(())
    }
    /// Frames for a while, long enough for anything that wants to happen.
    fn rest(app: &mut App, time: &mut u32) -> Result<()> {
        let start = Instant::now();
        until(app, time, "over", |_| {
            start.elapsed() > Duration::from_millis(500)
        })
    }
    let connected = || SEEN.connected.load(SeqCst);
    let seen_in = |app: &mut App, time: &mut u32| -> Result<()> {
        until(app, time, "in the headset", |app| {
            app.standing() == Standing::In
        })?;
        let before = SEEN.pictures.load(SeqCst);
        until(app, time, "drawn", |_| {
            SEEN.pictures.load(SeqCst) > before + 4
        })
    };

    // No SteamVR: the app opens, and veron does not start one.
    let id = first_window(&mut app, &mut time)?;
    rest(&mut app, &mut time)?;
    assert_eq!(app.standing(), Standing::Coming(None));
    app.attach();
    until(&mut app, &mut time, "told why", |app| {
        app.standing() == Standing::Coming(Some("SteamVR is not running".into()))
    })?;
    // It starts without its headset, which connects later.
    steam().server = Some(1);
    until(&mut app, &mut time, "told why", |app| {
        app.standing() == Standing::Coming(Some("the headset is not connected".into()))
    })?;
    steam().headset = true;
    seen_in(&mut app, &mut time)?;
    let mut size = drag_handle(&mut app, &mut time, id, [0.03, 0.02])?;

    // Passthrough is on in SteamVR only while there is a window for it.
    use ui::shell::Btn;
    let pass = |app: &mut App| ui::shell::click(&mut app.server.registry, Btn::Passthrough);
    let live = |app: &App| app.server.registry.desktop.shell.porthole.live;
    let set = |key: &str| steam().settings.get(key).copied();
    let on = || set("chromaKeyMode") == Some(2.) && set("chromaKeyColor") == Some(2.);
    assert_eq!(set("chromaKeyMode"), None);
    pass(&mut app);
    until(&mut app, &mut time, "on", |_| on())?;
    rest(&mut app, &mut time)?;
    assert!(!live(&app), "this Steam Link cannot");
    steam().passthrough = true;
    until(&mut app, &mut time, "live", live)?;
    assert!(app.backend.world().porthole.is_some());
    pass(&mut app);
    until(&mut app, &mut time, "off", |_| steam().settings.is_empty())?;
    pass(&mut app);
    until(&mut app, &mut time, "on", |_| on())?;

    // The headset comes off while he holds the window's resize handle.
    let w = &app.server.registry.windows[&id];
    let corner = geom::Pose(w.transform);
    let [x, y] = [w.geometry.size.w, w.geometry.size.h].map(|v| v as f32 * geom::M / 2.);
    let hand = corner.apply([x - 0.1, y - 0.25, 0.45]);
    let on = corner.apply([x + 0.01, -y - 0.01, 0.]);
    steam().hand = Some((pointing(hand, on), false));
    rest(&mut app, &mut time)?;
    steam().hand = Some((pointing(hand, on), true));
    until(&mut app, &mut time, "holding", |app| {
        app.server.registry.desktop.layout.drag.is_some()
    })?;
    steam().quit = true;
    until(&mut app, &mut time, "out", |_| !connected())?;
    assert!(app.server.registry.desktop.layout.drag.is_none(), "let go");
    assert!(steam().settings.is_empty(), "nothing left on");
    steam().hand = None;
    // SteamVR is still up, so whoever sent veron out wants it out.
    let scenes = SEEN.scenes.load(SeqCst);
    rest(&mut app, &mut time)?;
    assert!(matches!(app.standing(), Standing::Out(_)));
    assert_eq!(SEEN.scenes.load(SeqCst), scenes);
    let mut check = |app: &mut App, time: &mut u32| -> Result<()> {
        assert!(client.try_wait()?.is_none(), "the app is alive");
        let now = drag_handle(app, time, id, [0.01, 0.01])?;
        assert!(now[0] > size[0] && now[1] > size[1], "and answers");
        size = now;
        Ok(())
    };
    check(&mut app, &mut time)?;

    // SteamVR ends, and starts again: back in without being asked.
    steam().server = None;
    rest(&mut app, &mut time)?;
    check(&mut app, &mut time)?;
    steam().server = Some(2);
    seen_in(&mut app, &mut time)?;
    check(&mut app, &mut time)?;

    // SteamVR stops taking pictures, as when its server dies.
    rest(&mut app, &mut time)?;
    let before = SEEN.shutdowns.load(SeqCst);
    steam().broken = true;
    until(&mut app, &mut time, "out", |_| {
        SEEN.shutdowns.load(SeqCst) > before
    })?;
    steam().broken = false;
    seen_in(&mut app, &mut time)?;

    // Next time a game is there first. It keeps the scene, until he asks.
    (steam().quit, steam().server) = (true, None);
    until(&mut app, &mut time, "out", |_| !connected())?;
    rest(&mut app, &mut time)?;
    (steam().game, steam().server) = (true, Some(3));
    let scenes = SEEN.scenes.load(SeqCst);
    rest(&mut app, &mut time)?;
    assert_eq!(app.standing(), Standing::Out("a VR game is running".into()));
    assert_eq!(SEEN.scenes.load(SeqCst), scenes);
    app.attach();
    seen_in(&mut app, &mut time)?;
    check(&mut app, &mut time)?;

    drop(app);
    assert!(!connected());
    assert_eq!(SEEN.started.load(SeqCst), 0, "never starts SteamVR");
    assert_eq!(SEEN.stale.load(SeqCst), 0, "{SEEN:?}");
    Ok(())
}

/// A game's windows are only ever on the theater's screen, in game mode, the
/// newest first, whatever they do to themselves, and everything ends with the
/// last of them.
#[test]
#[ignore = "needs Vulkan, Xwayland, PyGObject and GTK3"]
fn a_game_opens_in_theater_and_game_mode() -> Result<()> {
    use std::io::Write;
    use ui::shell::{Btn, Panel};
    struct Pad;
    impl gamepad::Device for Pad {
        fn send(&mut self, _: &gamepad::Pad) -> Result<()> {
            Ok(())
        }
        fn rumble(&mut self, _: f32) -> Result<[f32; 2]> {
            Ok([0.; 2])
        }
    }
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let xdisplay = app.x11()?;
    let mut time = 0;
    let until = |app: &mut App, time: &mut u32, what: &str, done: &dyn Fn(&App) -> bool| {
        let start = Instant::now();
        while !done(app) {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(8), "never: {what}");
            frame(app, time, input::Sample::default())?
        }
        Ok(())
    };
    until(&mut app, &mut time, "XWayland", &|app| {
        app.server.wm.is_some()
    })?;
    let _other = gtk4(&app)?;
    until(&mut app, &mut time, "another window", &|app| {
        app.server.registry.windows.len() == 1
    })?;
    let other = *app.server.registry.windows.keys().next().unwrap();
    let r = &mut app.server.registry;
    let pads = std::rc::Rc::new(std::cell::Cell::new(0));
    let made = pads.clone();
    r.desktop.shell.game.open = Some(Box::new(move || {
        made.set(made.get() + 1);
        gamepad::player::Player::start(Box::new(Pad), std::sync::Arc::new(|| None))
    }));
    // A film is on, which the game takes over from.
    ui::shell::theater::show(r, other);
    ui::shell::click(r, Btn::Open(Panel::Launcher));
    ui::shell::playing(&mut r.desktop, 6);
    let mut game = scopeguard::guard(
        Command::new("python3")
            .args(["tests/x11_game.py", "steam_app_6"])
            .env("GDK_BACKEND", "x11")
            .env("DISPLAY", &xdisplay)
            .env_remove("WAYLAND_DISPLAY")
            .stdin(std::process::Stdio::piped())
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let screen = |app: &App| {
        let s = &app.server.registry.desktop.shell;
        let on = s.theater.screen.filter(|_| s.theater.active());
        on.filter(|_| s.game.on())
    };
    let mut tell = |what: &str| writeln!(game.stdin.as_mut().unwrap(), "{what}");
    until(&mut app, &mut time, "the first on the screen", &|app| {
        screen(app).is_some_and(|id| id != other)
    })?;
    let first = screen(&app).unwrap();
    // Its own window comes while the first is still there, and takes over.
    tell("main")?;
    until(&mut app, &mut time, "the second on the screen", &|app| {
        screen(app).is_some_and(|id| id != other && id != first)
    })?;
    let second = screen(&app).unwrap();
    until(&mut app, &mut time, "its full size", &|app| {
        let size = app.server.registry.windows[&second].geometry.size;
        [size.w, size.h] == geom::OUTPUT
    })?;
    let r = &app.server.registry;
    assert!(r.desktop.shell.theater.mini.is_empty());
    assert!(!r.shown(first) && r.shown(second));
    // Fullscreen or borderless and back, nobody is asked and it stays.
    for (what, size) in [
        ("full", None),
        ("window", None),
        ("borderless", Some([1600, 900])),
    ] {
        tell(what)?;
        for _ in 0..60 {
            frame(&mut app, &mut time, input::Sample::default())?;
            let t = &app.server.registry.desktop.shell.theater;
            assert_eq!((t.prompt, screen(&app)), (None, Some(second)), "{what}")
        }
        if let Some(size) = size {
            let g = app.server.registry.windows[&second].geometry.size;
            assert_eq!([g.w, g.h], size)
        }
    }
    // Its window made anew, as for some a change of mode does, theater and
    // the pad last through the time without one.
    tell("close")?;
    until(&mut app, &mut time, "only the main window", &|app| {
        !app.server.registry.windows.contains_key(&first)
    })?;
    tell("close")?;
    until(&mut app, &mut time, "no window", &|app| {
        app.server.registry.windows.len() == 1
    })?;
    assert_eq!(screen(&app), Some(second));
    tell("main")?;
    until(&mut app, &mut time, "it made anew", &|app| {
        screen(app).is_some_and(|id| id != second)
    })?;
    let first = screen(&app).unwrap();
    assert_eq!(pads.get(), 1);
    tell("main")?;
    until(&mut app, &mut time, "another over it", &|app| {
        screen(app).is_some_and(|id| id != first)
    })?;
    let second = screen(&app).unwrap();
    // Traded for an app beside the screen it goes on there, as it was, also
    // when it asks for a mode, and its icon trades it back.
    let r = &mut app.server.registry;
    let size = r.windows[&second].geometry.size;
    ui::shell::theater::pull(r, &[other]);
    ui::shell::click(r, Btn::Swap(other));
    tell("full")?;
    for _ in 0..90 {
        frame(&mut app, &mut time, input::Sample::default())?
    }
    let r = &mut app.server.registry;
    let t = &r.desktop.shell.theater;
    assert!(t.screen == Some(other) && t.is_mini(second));
    assert!(r.shown(second) && r.windows[&second].geometry.size == size);
    assert!(ui::shell::games::front(r, &[second]));
    assert!(r.desktop.shell.theater.is_mini(other));
    assert_eq!(screen(&app), Some(second));
    // Theater can end around a game, which is put away rather than on the
    // desktop, and its icon brings it back.
    ui::shell::theater::exit(&mut app.server.registry);
    until(&mut app, &mut time, "out of theater", &|app| {
        app.server.registry.desktop.shell.theater.screen.is_none()
    })?;
    let r = &mut app.server.registry;
    assert!(!r.desktop.shell.game.on() && !r.shown(first) && !r.shown(second));
    assert!(ui::shell::games::front(r, &[first, second]));
    until(&mut app, &mut time, "the game back", &|app| {
        screen(app) == Some(second)
    })?;
    // Its icon again turns to its other window.
    assert!(ui::shell::games::front(
        &mut app.server.registry,
        &[first, second]
    ));
    assert_eq!(screen(&app), Some(first));
    tell("close")?;
    until(&mut app, &mut time, "the second again", &|app| {
        screen(app) == Some(second)
    })?;
    // Leaving theater quits the game, all of it.
    tell("main")?;
    until(&mut app, &mut time, "a third", &|app| {
        screen(app).is_some_and(|id| id != second)
    })?;
    ui::shell::click(&mut app.server.registry, Btn::Exit);
    until(&mut app, &mut time, "the desktop, with no game", &|app| {
        let s = &app.server.registry.desktop.shell;
        s.theater.screen.is_none() && !s.game.on() && app.server.registry.windows.len() == 1
    })?;
    // The film's window is an ordinary one again.
    let r = &app.server.registry;
    assert!(r.windows.len() == 1 && r.shown(other));
    Ok(())
}
/// One veron hosts a lobby and another joins it: the film comes up on its
/// screen, each sees the other in their seat, and either can end it. Set
/// `VERON_TUNNEL` to have it go through Cloudflare, and `VERON_SCENE_DIR` to
/// keep the pictures.
#[test]
#[ignore = "needs Vulkan, mpv and web/dist"]
fn two_verons_watch_together() -> Result<()> {
    use crate::lobby::{Status, guest::APP};
    use geom::Pose;
    use scene::{
        View,
        tests::{eye, png},
    };
    use ui::shell::{
        Btn, Panel, click,
        lobby::{Act, Field},
        theater,
    };
    use vulkan::{Raster, Viewport};
    let mut times = [0; 2];
    let mut apps = [headless()?, headless()?];
    for app in &mut apps {
        app.server.initial_size = Some(layout::DEFAULT)
    }
    let _client = scopeguard::guard(
        Command::new("mpv")
            .args([
                "--no-config",
                "--no-terminal",
                "--image-display-duration=inf",
            ])
            .arg("thumbnails/Orrery.png")
            .env("WAYLAND_DISPLAY", apps[0].socket.socket_name().unwrap())
            .env_remove("DISPLAY")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let film = first_window(&mut apps[0], &mut times[0])?;
    for (app, name) in apps.iter_mut().zip(["Pxl", "Fox"]) {
        let d = &mut app.server.registry.desktop;
        let link = &mut d.shell.lobby.link;
        link.local = std::env::var_os("VERON_TUNNEL").is_none();
        link.settings.name = name.into();
        link.display = Some(app.socket.socket_name().unwrap().into())
    }
    apps[0]
        .server
        .registry
        .desktop
        .shell
        .lobby
        .link
        .settings
        .password = "paws".into();
    let pictures = pictures();
    for app in &mut apps {
        dress(app, &pictures)?
    }
    // Both talk, and what they hear is kept.
    let says = std::sync::Arc::new(crate::lobby::voice::speech());
    for app in &mut apps {
        let link = &mut app.server.registry.desktop.shell.lobby.link;
        link.stage.says = says.clone();
        link.settings.captions = std::env::var_os("VERON_SPEECH_SAMPLE").is_some()
    }
    // How the guest holds their left stick.
    let push = std::cell::Cell::new([0.; 2]);
    // What their right hand points at, if it is anything.
    let aim = std::cell::Cell::new(None);
    let mut run = |apps: &mut [App; 2], what: &str, done: &dyn Fn(&[App; 2]) -> bool| {
        let start = Instant::now();
        while !done(apps) {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(40), "never {what}");
            for (i, (app, time)) in apps.iter_mut().zip(&mut times).enumerate() {
                // Their hands, held up a little before them.
                let head = eye([0.1, 1.2, 0.2], 0.3, 0.);
                let hand = |x| Some(Pose(head).translate_local(x, -0.3, -0.35));
                let mut hands = [hand(-0.2), hand(0.2)];
                if let Some(to) = aim.get().filter(|_| i == 1) {
                    hands[1] = Some(pointing(Pose(hands[1].unwrap()).origin(), to))
                }
                // A stick scrolls what its laser is on. This one is to walk.
                if i == 1 && push.get() != [0.; 2] {
                    let [x, y, z] = Pose(hands[0].unwrap()).origin();
                    hands[0] = Some(pointing([x, y, z], [x, y - 1., z - 0.2]))
                }
                let sample = input::Sample {
                    poses: hands,
                    hands,
                    sticks: [if i == 1 { push.get() } else { [0.; 2] }, [0.; 2]],
                    ..Default::default()
                };
                *time += 16;
                let t = *time;
                app.tick(t, |server, pointer| {
                    server.registry.desktop.shell.head = Some(head);
                    pointer.deliver(server, sample, t);
                    Ok(())
                })?
            }
        }
        Ok(())
    };
    let rest = |ms: u64| {
        let until = Instant::now() + Duration::from_millis(ms);
        move |_: &[App; 2]| Instant::now() > until
    };
    let size = [1600, 1000];
    let gpus = [&apps[0], &apps[1]].map(|a| a.backend.gpu.clone());
    let mut viewports = vec![];
    for gpu in &gpus {
        viewports.push(Viewport::new(&Raster::new(gpu, size)?)?)
    }
    let mut look = |apps: &[App; 2], of: usize, name: &str, [yaw, pitch, wide]: [f32; 3]| {
        let scene = apps[of].backend.world();
        let head = Pose(scene.sky.frame).then(eye([0.; 3], yaw, pitch));
        let tall = wide * 0.625;
        let view = View {
            pose: head,
            fov: [-wide, wide, tall, -tall],
        };
        let viewport = &mut viewports[of];
        scene::draw(viewport, &view, &scene, 3., &[], &[])?;
        png(name, size, &viewport.texture.pixels()?)
    };
    let panel = [0., -0.35, 0.55];
    fn press(app: &mut App, b: Btn) {
        click(&mut app.server.registry, b)
    }
    fn shell(app: &App) -> &ui::shell::Shell {
        &app.server.registry.desktop.shell
    }
    // Whether there is nothing but black on the screen.
    fn black(app: &mut App) -> Result<bool> {
        let screen = shell(app).theater.screen.unwrap();
        let pixels = app.backend.texture(screen).pixels()?;
        Ok(pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[..3].iter().all(|v| *v < 12)))
    }
    // The host, in theater, opens its menu.
    theater::show(&mut apps[0].server.registry, film);
    run(&mut apps, "rested", &rest(1500))?;
    apps[0].server.registry.desktop.shell.theater.menu = true;
    press(&mut apps[0], Btn::Open(Panel::Theater));
    run(&mut apps, "rested", &rest(800))?;
    look(&apps, 0, "lobby-menu", panel)?;
    press(&mut apps[0], Btn::Lobby(Act::Host));
    run(&mut apps, "open", &|a| {
        !matches!(
            shell(&a[0]).lobby.link.status,
            Status::Opening | Status::Late
        )
    })?;
    let Status::Hosting(code) = shell(&apps[0]).lobby.link.status.clone() else {
        panic!("{:?}", shell(&apps[0]).lobby.link.trouble)
    };
    // The guest is asked for the password, and types it.
    press(&mut apps[1], Btn::Open(Panel::Lobby));
    press(&mut apps[1], Btn::Lobby(Act::Type(Field::Code)));
    for c in "Seasonal deck organ".chars() {
        press(
            &mut apps[1],
            match c {
                ' ' => Btn::Code(57),
                c => Btn::Key(c),
            },
        )
    }
    run(&mut apps, "rested", &rest(600))?;
    look(&apps, 1, "lobby-typing", [0., -0.55, 0.65])?;
    let link = &mut apps[1].server.registry.desktop.shell.lobby;
    link.join(&code);
    run(&mut apps, "asked", &|a| {
        shell(&a[1]).lobby.field == Some(Field::Key)
    })?;
    assert_eq!(shell(&apps[0]).lobby.link.members.len(), 1);
    for c in "paws".chars() {
        press(&mut apps[1], Btn::Key(c))
    }
    press(&mut apps[1], Btn::Lobby(Act::Done));
    run(&mut apps, "the film", &|a| {
        let r = &a[1].server.registry;
        let screen = r.desktop.shell.theater.screen;
        screen.is_some_and(|id| chrome::label(&r.windows[&id]).0 == APP)
    })?;
    run(&mut apps, "seen", &|a| {
        a.iter().all(|a| {
            let link = &shell(a).lobby.link;
            link.members.len() == 2 && link.others.iter().any(|o| o.body.head.is_some())
        })
    })?;
    run(&mut apps, "rested", &rest(5000))?;
    // They hear each other, from the side the other sits on.
    let speaks = |a: &[App; 2], i: usize| {
        let link = &shell(&a[i]).lobby.link;
        link.level(1 - i as u16).is_some()
    };
    run(&mut apps, "heard", &|a| speaks(a, 0) && speaks(a, 1))?;
    if std::env::var_os("VERON_SPEECH_SAMPLE").is_some() {
        run(&mut apps, "written down", &|a| {
            a.iter().all(|a| {
                let people = &shell(a).lobby.people;
                people[0].said().split(' ').count() > 5
            })
        })?
    }
    for app in &apps {
        let link = &shell(app).lobby.link;
        let played = link.stage.played.lock().unwrap().clone();
        let loud = |part: &[[f32; 2]], i: usize| part.iter().map(|v| v[i] * v[i]).sum::<f32>();
        // Not in a pause.
        let ears = played.chunks(24000).map(|v| [loud(v, 0), loud(v, 1)]);
        let [left, right] = ears
            .max_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])))
            .unwrap();
        assert!(left > 0. && right > 0. && (left / right).ln().abs() > 0.3)
    }
    run(&mut apps, "speaking again", &|a| speaks(a, 0))?;
    run(&mut apps, "rested", &rest(400))?;
    look(&apps, 0, "lobby-speaks", [-1.2, 0.3, 0.8])?;
    look(&apps, 0, "lobby-host", panel)?;
    look(&apps, 0, "lobby-host-beside", [1.2, -0.2, 1.])?;
    look(&apps, 0, "lobby-host-other-side", [-1.2, -0.2, 1.])?;
    look(&apps, 1, "lobby-guest", [0., 0., 1.2])?;
    let [host, guest] = [0, 1].map(|i| shell(&apps[i]).theater.seat());
    assert_ne!(host, guest);
    // The guest looks at their panel, and takes another seat there.
    apps[1].server.registry.desktop.shell.theater.menu = true;
    press(&mut apps[1], Btn::Open(Panel::Theater));
    press(&mut apps[1], Btn::Seat(host));
    press(&mut apps[1], Btn::Seat(3));
    run(&mut apps, "moved", &|a| shell(&a[1]).theater.seat() == 3)?;
    run(&mut apps, "rested", &rest(1000))?;
    look(&apps, 1, "lobby-guest-panel", panel)?;
    // With the panel closed, a chair they point at is one to sit in.
    press(&mut apps[1], Btn::Open(Panel::Theater));
    let d = &apps[1].server.registry.desktop;
    let next = &d.shell.theater.room().world.unwrap().plan().seats[4];
    let ([x, z], _) = next.middle();
    let frame = ui::shell::lobby::frame(d).unwrap();
    aim.set(Some(Pose(frame).apply([x, next.eye[1] - 0.45, z])));
    run(&mut apps, "a chair", &|a| {
        let frame = &a[1].server.registry.desktop.frame;
        frame.iter().any(|s| s.key == "chair.4")
    })?;
    run(&mut apps, "rested", &rest(700))?;
    look(&apps, 1, "lobby-chair", [1.5, -0.5, 1.1])?;
    aim.set(None);
    // The host looks at the guest's page, has them louder, and sends them an
    // avatar, which is on them at once as they wear none of their own.
    press(&mut apps[0], Btn::Lobby(Act::Who(1)));
    press(&mut apps[0], Btn::Lobby(Act::Volume(1)));
    if std::env::var_os("VERON_AVATARS").is_some() {
        use ui::shell::dressing;
        let plain = Btn::Dress(dressing::Act::Avatar(0));
        press(&mut apps[1], plain);
        run(&mut apps, "rested", &rest(1500))?;
        let closet = &shell(&apps[0]).dressing.closet;
        let last = closet.avatars.len() - 1;
        press(&mut apps[0], Btn::Lobby(Act::Give(last)));
        run(&mut apps, "given", &|a| {
            shell(&a[1]).dressing.closet.news.is_some()
        })?;
        run(&mut apps, "rested", &rest(3000))?;
        press(&mut apps[1], Btn::Open(Panel::Theater));
        run(&mut apps, "rested", &rest(1500))?;
        look(&apps, 1, "lobby-sent", panel)?
    }
    run(&mut apps, "rested", &rest(800))?;
    look(&apps, 0, "lobby-person", panel)?;
    press(&mut apps[0], Btn::Lobby(Act::Everyone));
    // The host's room is everyone's.
    press(&mut apps[0], Btn::Lights);
    let room = theater::Scene::Room(environment::World::Penthouse);
    press(&mut apps[0], Btn::Scene(room));
    run(&mut apps, "followed", &|a| {
        let [host, guest] = [0, 1].map(|i| shell(&a[i]).theater.room());
        host == guest
    })?;
    run(&mut apps, "rested", &rest(1500))?;
    look(&apps, 1, "lobby-penthouse", [0., 0., 1.2])?;
    look(&apps, 1, "lobby-penthouse-beside", [1.2, -0.2, 1.])?;
    look(&apps, 1, "lobby-penthouse-other-side", [-1.2, -0.2, 1.])?;
    // The guest gets up, walks to where the host can see them, and sits down
    // again.
    push.set([-0.5, -1.]);
    run(&mut apps, "up", &rest(900))?;
    push.set([0.; 2]);
    run(&mut apps, "rested", &rest(700))?;
    assert!(shell(&apps[1]).theater.stood());
    assert!(shell(&apps[0]).lobby.link.others[0].body.stands);
    look(&apps, 0, "lobby-stood", [-0.6, -0.2, 1.2])?;
    look(&apps, 0, "lobby-stood-beside", [0.6, -0.2, 1.2])?;
    look(&apps, 1, "lobby-walked", [0., 0., 1.2])?;
    let seat = shell(&apps[1]).theater.seat();
    press(&mut apps[1], Btn::Seat(seat));
    run(&mut apps, "sat", &|a| {
        !shell(&a[0]).lobby.link.others[0].body.stands
    })?;
    // The host takes the film off the screen: both stay, the guest before a
    // black one, and it goes back on.
    assert!(!black(&mut apps[1])?, "there is no film");
    press(&mut apps[0], Btn::TakeOut);
    let taken = Instant::now();
    while !black(&mut apps[1])? {
        anyhow::ensure!(taken.elapsed() < Duration::from_secs(10), "it stays bright");
        run(&mut apps, "rested", &rest(50))?
    }
    println!("dark for the guest after {:?}", taken.elapsed());
    run(&mut apps, "rested", &rest(1000))?;
    let t = &shell(&apps[0]).theater;
    assert!(t.active() && t.screen.is_none() && t.is_mini(film));
    assert!(shell(&apps[1]).theater.active());
    look(&apps, 0, "lobby-taken-out", [0., -0.25, 1.])?;
    look(&apps, 1, "lobby-empty", [0., 0., 1.2])?;
    press(&mut apps[0], Btn::Swap(film));
    run(&mut apps, "rested", &rest(2500))?;
    assert_eq!(shell(&apps[0]).theater.screen, Some(film));
    look(&apps, 1, "lobby-again", [0., 0., 1.2])?;
    // The film's own app leaves fullscreen: it goes beside the screen, and
    // theater goes on.
    ui::shell::theater::request(&mut apps[0].server.registry, film, false);
    run(&mut apps, "rested", &rest(1000))?;
    let t = &shell(&apps[0]).theater;
    assert!(t.active() && t.screen.is_none() && t.is_mini(film));
    press(&mut apps[0], Btn::Swap(film));
    run(&mut apps, "rested", &rest(2500))?;
    assert_eq!(shell(&apps[0]).theater.screen, Some(film));
    // Muted, the other sees it.
    press(&mut apps[1], Btn::Lobby(Act::Mic));
    run(&mut apps, "muted", &|a| {
        let link = &shell(&a[0]).lobby.link;
        link.members[1].muted && link.level(1).is_none()
    })?;
    run(&mut apps, "rested", &rest(800))?;
    look(&apps, 0, "lobby-muted", [-1.2, -0.2, 1.])?;
    look(&apps, 0, "lobby-muted-beside", [1.2, -0.2, 1.])?;
    // Leaving theater would close it, so it asks first.
    press(&mut apps[0], Btn::Exit);
    run(&mut apps, "rested", &rest(800))?;
    look(&apps, 0, "lobby-leave", panel)?;
    press(&mut apps[0], Btn::Lobby(Act::Stay));
    assert!(shell(&apps[0]).theater.active());
    // It closes, and the guest is back on their desktop.
    press(&mut apps[0], Btn::Exit);
    press(&mut apps[0], Btn::Lobby(Act::Exit));
    run(&mut apps, "over", &|a| {
        let r = &a[1].server.registry;
        !r.desktop.shell.theater.active() && r.windows.is_empty()
    })?;
    let link = &shell(&apps[1]).lobby.link;
    assert_eq!(link.status, Status::Off);
    assert_eq!(link.trouble.as_deref(), Some("The lobby has closed"));
    assert!(!shell(&apps[0]).theater.active());
    Ok(())
}
/// A browser joins a lobby, takes another seat, and is told when it closes.
/// Set `VERON_TUNNEL` to have it come through Cloudflare, and
/// `VERON_SCENE_DIR` to keep the pictures.
#[test]
#[ignore = "needs Vulkan, mpv, PipeWire, Chrome, bun and web/dist"]
fn a_browser_watches_along() -> Result<()> {
    use crate::lobby::{self, Status};
    use ui::shell::{Btn, click, lobby::Act, theater};
    let mut time = 0;
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    // Something that moves, and hums where nobody but the lobby hears it.
    let _film = scopeguard::guard(
        Command::new("mpv")
            .args(["--no-config", "--no-terminal", "--ao=pipewire"])
            .env("PIPEWIRE_AUTOCONNECT", "false")
            .arg("--audio-file=av://lavfi:sine=f=440:d=600")
            .arg("av://lavfi:testsrc2=s=1280x720:r=60:d=600")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("DISPLAY")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let film = first_window(&mut app, &mut time)?;
    let tunnel = std::env::var_os("VERON_TUNNEL").is_some();
    let link = &mut app.server.registry.desktop.shell.lobby.link;
    link.local = !tunnel;
    link.settings.name = "Pxl".into();
    link.settings.password = "paws".into();
    link.stage.says = std::sync::Arc::new(lobby::voice::speech());
    let captions = std::env::var_os("VERON_SPEECH_SAMPLE").is_some();
    link.settings.captions = captions;
    let pictures = pictures();
    dress(&mut app, &pictures)?;
    theater::show(&mut app.server.registry, film);
    click(&mut app.server.registry, Btn::Lobby(Act::Host));
    let mut step = |app: &mut App| {
        std::thread::sleep(Duration::from_millis(8));
        time += 16;
        app.tick(time, |server, pointer| {
            let head = scene::tests::eye([0.1, 1.2, 0.2], 0.3, 0.);
            server.registry.desktop.shell.head = Some(head);
            pointer.deliver(server, input::Sample::default(), time);
            Ok(())
        })
    };
    let start = Instant::now();
    let code = loop {
        let link = &app.server.registry.desktop.shell.lobby.link;
        match &link.status {
            Status::Hosting(code) => break code.clone(),
            Status::Off => anyhow::bail!("no lobby: {:?}", link.trouble),
            _ => {}
        }
        anyhow::ensure!(start.elapsed() < Duration::from_secs(40), "no tunnel");
        step(&mut app)?
    };
    let address = match tunnel {
        true => lobby::link(&code),
        false => format!("http://{code}/"),
    };
    let mut browser = scopeguard::guard(
        Command::new("bun")
            .args(["scripts/guest.ts", &address, "paws"])
            .args(std::env::var_os("VERON_SCENE_DIR"))
            .current_dir("web")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let start = Instant::now();
    let mut seats = std::collections::BTreeSet::new();
    let (mut came, mut heard, mut muted, mut said) = (None, false, false, false);
    let mut filmed = false;
    let ended = loop {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(150), "it hangs");
        step(&mut app)?;
        // They get to see a camera that is out, too.
        if came.is_some() && !app.server.registry.desktop.shell.camera.open() {
            use ui::shell::camera::Act;
            for act in [Act::Toggle, Act::Flip] {
                click(&mut app.server.registry, Btn::Camera(act))
            }
        }
        let link = &app.server.registry.desktop.shell.lobby.link;
        if let Some(them) = link.members.iter().find(|p| p.name == "Fox") {
            came.get_or_insert_with(Instant::now);
            seats.insert(them.seat);
            heard |= link.level(them.id).is_some();
            muted |= them.muted;
            filmed |= link.others.iter().any(|o| o.body.camera.is_some());
            let people = &app.server.registry.desktop.shell.lobby.people;
            said |= people.iter().any(|p| p.said().split(' ').count() > 5);
        }
        // It has seen everything by now.
        if came.is_some_and(|v| v.elapsed() > Duration::from_secs(36)) && link.status != Status::Off
        {
            assert!(link.others.iter().any(|o| o.body.head.is_some()));
            click(&mut app.server.registry, Btn::Lobby(Act::Leave))
        }
        if let Some(ended) = browser.try_wait()? {
            break ended;
        }
    };
    assert!(ended.success());
    assert_eq!(seats.len(), 2, "they stayed in their seat");
    assert!(heard && muted, "heard: {heard}, muted: {muted}");
    assert!(filmed, "nobody saw their camera");
    assert!(said || !captions, "nothing was written down");
    Ok(())
}
/// The camera on theater's panel, its window in each way it is used, and the
/// photos it takes, in which we are with a friend and nothing of the desktop is.
/// `VERON_SCENE_DIR` keeps the pictures, and `VERON_AVATARS` has us wear one.
#[test]
#[ignore = "needs Vulkan and mpv"]
fn a_camera_takes_pictures_of_everyone_here() -> Result<()> {
    use geom::{Matrix, Pose};
    use scene::{
        View,
        tests::{eye, png},
    };
    use ui::shell::{
        Btn, Panel, camera,
        camera::Act,
        click, lobby,
        theater::{self, TimeOfDay},
    };
    use vulkan::{Raster, Viewport};
    let mut app = headless()?;
    app.server.initial_size = Some(layout::DEFAULT);
    let _client = scopeguard::guard(
        Command::new("mpv")
            .args([
                "--no-config",
                "--no-terminal",
                "--no-audio",
                "--image-display-duration=inf",
            ])
            .arg("thumbnails/Lanterns.png")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("DISPLAY")
            .spawn()?,
        |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        },
    );
    let mut time = 0;
    let film = first_window(&mut app, &mut time)?;
    let portraits = pictures();
    let photos = portraits.join("photos");
    dress(&mut app, &portraits)?;
    let r = &mut app.server.registry;
    r.desktop.shell.screenshot.folder = Some(photos.clone());
    // A friend sits beside us, with a camera of theirs.
    let friend = |id, name: &str, seat| crate::lobby::wire::Member {
        id,
        name: name.into(),
        seat,
        muted: false,
        item: None,
        look: Default::default(),
    };
    theater::show(r, film);
    click(
        r,
        Btn::Scene(theater::Scene::Room(environment::World::Penthouse)),
    );
    click(r, Btn::TimeOfDay(TimeOfDay::Sunset));
    let home = r.desktop.shell.theater.seat();
    let link = &mut r.desktop.shell.lobby.link;
    link.members = vec![friend(0, "Pxl", home), friend(1, "Fox", home + 1)];
    let head = eye([0.05, 1.45, 0.], 0., 0.);
    let mut go = |app: &mut App, frames: usize, sticks: [[f32; 2]; 2]| -> Result<()> {
        for _ in 0..frames {
            let link = &mut app.server.registry.desktop.shell.lobby.link;
            link.pretend(&[(1, eye([0., -0.05, 0.], -0.5, 0.))], &[]);
            link.others[0].body.camera = Some(eye([0.1, 0.1, -0.9], 2.9, -0.1));
            let hand = |x, y| Some(Pose(head).translate_local(x, y, -0.32));
            let poses = [hand(-0.24, -0.42), hand(0.24, -0.42)];
            let mut sample = input::Sample {
                poses,
                sticks,
                ..Default::default()
            };
            sample.scrolls();
            time += 16;
            app.tick(time, |server, pointer| {
                server.registry.desktop.shell.head = Some(head);
                pointer.deliver(server, sample, time);
                Ok(())
            })?;
            std::thread::sleep(Duration::from_millis(4))
        }
        Ok(())
    };
    let still = [[0.; 2]; 2];
    let size = [1500, 1000];
    let mut viewport = Viewport::new(&Raster::new(&app.backend.gpu, size)?)?;
    let mut look = |app: &App, name: &str, from: Matrix, wide: f32| -> Result<()> {
        let view = View {
            pose: from,
            fov: [-wide, wide, wide / 1.5, -wide / 1.5],
        };
        let scene = app.backend.world();
        scene::photograph(&mut viewport, &view, &scene, &[], &[])?;
        png(name, size, &viewport.texture.pixels()?)
    };
    fn press(app: &mut App, act: Act) {
        click(&mut app.server.registry, Btn::Camera(act))
    }
    go(&mut app, 260, still)?;
    app.server.registry.desktop.shell.theater.menu = true;
    click(&mut app.server.registry, Btn::Open(Panel::Theater));
    go(&mut app, 60, still)?;
    look(&app, "camera-button", eye([0., 1.4, 0.2], 0., -0.35), 0.62)?;
    press(&mut app, Act::Toggle);
    app.server.registry.desktop.shell.theater.menu = false;
    // Our avatar comes while the window is there.
    let start = Instant::now();
    while camera::people(&app.server.registry).len() < 2 {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(20),
            "someone is missing"
        );
        go(&mut app, 1, still)?
    }
    println!("everyone is there after {:?}", start.elapsed());
    go(&mut app, 40, still)?;
    let ahead = eye([0., 1.45, 0.], 0., -0.07);
    look(&app, "camera-window", ahead, 0.45)?;
    press(&mut app, Act::Flip);
    go(&mut app, 30, still)?;
    look(&app, "camera-flipped", ahead, 0.45)?;
    press(&mut app, Act::Zoom(-1));
    press(&mut app, Act::Timer);
    go(&mut app, 100, still)?;
    look(&app, "camera-timer", ahead, 0.45)?;
    // It takes one by itself, and one at once.
    let count = || std::fs::read_dir(&photos).map_or(0, Iterator::count);
    let develop = |app: &mut App, go: &mut dyn FnMut(&mut App) -> Result<()>, all| {
        let start = Instant::now();
        while count() < all {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(15), "no photo {all}");
            go(app)?
        }
        // What is still being written is not one yet.
        std::thread::sleep(Duration::from_millis(300));
        Ok(())
    };
    let mut on = |app: &mut App| go(app, 1, still);
    develop(&mut app, &mut on, 1)?;
    // As a drone it goes round, and finds us from there.
    press(&mut app, Act::Zoom(1));
    press(&mut app, Act::Drone);
    go(&mut app, 95, [[0.75, 1.], [0.; 2]])?;
    go(&mut app, 40, [[0.; 2], [0., -0.4]])?;
    go(&mut app, 30, still)?;
    press(&mut app, Act::Flip);
    go(&mut app, 20, still)?;
    assert!(!app.server.registry.desktop.shell.theater.stood());
    look(&app, "camera-drone", ahead, 0.7)?;
    press(&mut app, Act::Take);
    let mut on = |app: &mut App| go(app, 1, still);
    develop(&mut app, &mut on, 2)?;
    go(&mut app, 40, still)?;
    // The friend's, from where we are.
    let d = &app.server.registry.desktop;
    let theirs = lobby::cameras(d);
    assert_eq!(theirs.len(), 1);
    let from = Pose(head).origin();
    let to = Pose(theirs[0].1).origin();
    let [x, y, z]: [f32; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let toward = eye(from, x.atan2(-z), y.atan2(x.hypot(z)));
    look(&app, "camera-friend", toward, 0.45)?;
    if let Ok(dir) = std::env::var("VERON_SCENE_DIR") {
        let mut all: Vec<_> = std::fs::read_dir(&photos)?
            .map(|f| Ok(f?.path()))
            .collect::<Result<_>>()?;
        all.sort();
        for (from, name) in all.iter().zip(["photo-timed", "photo-drone"]) {
            std::fs::copy(from, format!("{dir}/{name}.png"))?;
        }
    }
    // What it costs: the scene as the window has it, and for an eye.
    let r = &app.server.registry;
    let view = camera::view(&r.desktop).unwrap();
    let world = app.backend.sees(r)?;
    assert!(world.people.len() == 2 && world.quads.len() == 1);
    for (what, size) in [
        ("the window", [640, 360]),
        ("a photo", [2560, 1440]),
        ("an eye", [2064, 2208]),
    ] {
        let start = Instant::now();
        let mut viewport = Viewport::new(&Raster::new(&app.backend.gpu, size)?)?;
        let made = start.elapsed();
        let mut times: Vec<_> = (0..30)
            .map(|_| {
                let start = Instant::now();
                scene::photograph(&mut viewport, &view, &world, &[], &[])?;
                let told = start.elapsed();
                viewport.texture.wait()?;
                Ok((start.elapsed(), told))
            })
            .collect::<Result<_>>()?;
        times.sort();
        let (whole, told) = times[times.len() / 2];
        println!("{what}: {whole:?}, of it {told:?} on this thread; {made:?} to begin")
    }
    Ok(())
}
/// A trigger held down drags: within a window and past its edges, from one
/// window to another, and a window by the title bar its app draws.
#[test]
#[ignore = "needs Vulkan, PyGObject and GTK4"]
fn the_trigger_drags() -> Result<()> {
    use geom::Pose;
    use std::io::{BufRead, BufReader};
    use std::sync::mpsc;
    let mut app = headless()?;
    app.server.initial_size = Some([400, 300]);
    let mut clients = vec![];
    for _ in 0..2 {
        let mut child = Command::new("python3")
            .arg("tests/drag.py")
            .env("GDK_BACKEND", "wayland")
            .env("WAYLAND_DISPLAY", app.socket.socket_name().unwrap())
            .env_remove("WAYLAND_SOCKET")
            .stdout(std::process::Stdio::piped())
            .spawn()?;
        let (tx, said) = mpsc::channel();
        let out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            out.lines()
                .map_while(Result::ok)
                .all(|l| tx.send(l).is_ok())
        });
        let child = scopeguard::guard(child, |mut c| {
            let _ = c.kill();
            let _ = c.wait();
        });
        let (start, mut time) = (Instant::now(), 0);
        while app.server.registry.windows.iter().filter(settled).count() <= clients.len() {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(8), "no window");
            frame(&mut app, &mut time, input::Sample::default())?
        }
        clients.push((child, said))
    }
    let mut time = 100_000;
    for _ in 0..60 {
        frame(&mut app, &mut time, input::Sample::default())?
    }
    let ids: Vec<_> = app.server.registry.windows.keys().copied().collect();
    let at = |app: &App, id, x: f64, y: f64| {
        let w = &app.server.registry.windows[&id];
        aim_pose(w, w.geometry.loc.x as f64 + x, w.geometry.loc.y as f64 + y)
    };
    // The hand goes there and takes its time.
    let go = |app: &mut App, time: &mut u32, to, held: bool| -> Result<()> {
        let mut sample = input::Sample {
            poses: [None, Some(to)],
            ..Default::default()
        };
        (sample.buttons[0], sample.clicks[1]) = (held, held);
        for _ in 0..40 {
            frame(app, time, sample)?
        }
        Ok(())
    };
    let heard = |of: usize| clients[of].1.try_iter().collect::<Vec<String>>();
    // On the field, a little to the right, then far past the window's edge.
    let from = at(&app, ids[0], 200., 250.);
    go(&mut app, &mut time, from, false)?;
    go(&mut app, &mut time, from, true)?;
    let by = |heard: &[String]| -> Option<[i32; 2]> {
        let mut n = heard.last()?.split(' ').skip(1).map(|n| n.parse().unwrap());
        Some([n.next()?, n.next()?])
    };
    for to in [40., 700., -500.] {
        let there = at(&app, ids[0], 200. + to, 250.);
        go(&mut app, &mut time, there, true)?;
        let [x, y] = by(&heard(0)).expect("the app is dragged on");
        assert!(
            (x as f64 - to).abs() < 4. && y.abs() < 4,
            "{x} {y} for {to}"
        );
    }
    let there = at(&app, ids[0], 200., 250.);
    go(&mut app, &mut time, there, false)?;
    let said = heard(0);
    assert!(
        said.last().is_some_and(|l| l.starts_with("end")),
        "{said:?}"
    );
    assert_eq!(heard(1), [""; 0], "the other window had none of it");
    // The word, from the one window to the other.
    let from = at(&app, ids[0], 200., 150.);
    go(&mut app, &mut time, from, false)?;
    go(&mut app, &mut time, from, true)?;
    let near = at(&app, ids[0], 230., 150.);
    go(&mut app, &mut time, near, true)?;
    assert!(app.server.dragged.is_some(), "it is in the hand");
    let there = at(&app, ids[1], 200., 150.);
    go(&mut app, &mut time, there, true)?;
    go(&mut app, &mut time, there, false)?;
    assert!(app.server.dragged.is_none());
    assert_eq!(heard(1), ["dropped a word"]);
    // The window itself, by its title.
    let place = |app: &App| {
        let tiles = app.server.registry.desktop.layout.tiles();
        tiles.iter().find(|t| t.id == ids[0]).unwrap().at
    };
    let before = place(&app);
    let from = at(&app, ids[0], 200., 50.);
    go(&mut app, &mut time, from, false)?;
    go(&mut app, &mut time, from, true)?;
    let there = Pose(from).translate_local(-0.3, 0., 0.);
    go(&mut app, &mut time, there, true)?;
    assert!(matches!(
        app.server.registry.desktop.layout.drag,
        Some(layout::Drag::Bar { .. })
    ));
    go(&mut app, &mut time, there, false)?;
    assert!(app.server.registry.desktop.layout.drag.is_none());
    let after = place(&app);
    assert!(after[0][3] < before[0][3] - 0.1, "{before:?} {after:?}");
    Ok(())
}
