use pangocairo::cairo::{self, ImageSurface};
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{
        Arc, LazyLock, Mutex,
        mpsc::{Sender, channel},
    },
};
thread_local! {static CACHE:std::cell::RefCell<HashMap<String,Option<ImageSurface>>>=Default::default();}
pub fn icon(app: &str) -> Option<ImageSurface> {
    CACHE.with_borrow_mut(|cache| {
        cache
            .entry(app.to_owned())
            .or_insert_with(|| load(app))
            .clone()
    })
}
/// The app ID of the windows services/capture.py opens.
const CAPTURE: &str = "veron-capture";
/// A glyph on a tile, for what has no icon of its own.
fn tile(glyph: crate::glyph::Glyph) -> Result<ImageSurface, anyhow::Error> {
    let size = 52.;
    let surface = ImageSurface::create(cairo::Format::ARgb32, size as i32, size as i32)?;
    let c = cairo::Context::new(&surface)?;
    crate::chrome::round(&c, 0., 0., size, size, size * 0.24);
    c.set_source_rgb(0.2, 0.17, 0.32);
    c.fill()?;
    c.set_source_rgb(1., 1., 1.);
    glyph.draw(&c, [size / 2.; 2], size * 0.62)?;
    Ok(surface)
}
fn load(app: &str) -> Option<ImageSurface> {
    use gdk_pixbuf::Pixbuf;
    if let Some(path) = app.strip_prefix("file:") {
        return convert(Pixbuf::from_file_at_scale(path, 128, 128, false).ok()?);
    }
    if app == CAPTURE {
        return tile(crate::glyph::Glyph::Hdmi).ok();
    }
    if app.is_empty() || app.contains('/') || app.contains('\0') {
        return None;
    }
    let mut roots = vec![
        "/usr/share".to_owned(),
        "/usr/local/share".to_owned(),
        "/var/lib/flatpak/exports/share".to_owned(),
    ];
    if let Ok(h) = std::env::var("HOME") {
        roots.push(format!("{h}/.local/share"))
    }
    let mut names = vec![app.to_owned(), app.to_lowercase()];
    for root in &roots {
        if let Ok(s) = std::fs::read_to_string(format!("{root}/applications/{app}.desktop"))
            && let Some(n) = s.lines().find_map(|l| l.strip_prefix("Icon="))
            && !n.contains('/')
        {
            names.insert(0, n.into())
        }
    }
    for n in names {
        let themed = roots.iter().flat_map(|root| {
            let dirs = ["48x48", "64x64", "128x128", "256x256", "32x32", "scalable"];
            dirs.map(|dir| {
                let ext = if dir == "scalable" { "svg" } else { "png" };
                format!("{root}/icons/hicolor/{dir}/apps/{n}.{ext}")
            })
        });
        // Where icons that belong to no theme are.
        let loose = ["png", "svg"].map(|ext| format!("/usr/share/pixmaps/{n}.{ext}"));
        for path in themed.chain(loose) {
            if !std::path::Path::new(&path).is_file() {
                continue;
            }
            if let Ok(p) = Pixbuf::from_file_at_scale(path, 52, 52, false) {
                return convert(p);
            }
        }
    }
    None
}

/// A picture for the shell, decoded away from the frame.
pub struct Art {
    path: String,
    pixels: Vec<u8>,
    size: [i32; 2],
}
/// Its pixels stay out of a drawing's revision.
impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}{:?}", self.path, self.size)
    }
}
impl Art {
    pub fn surface(&self) -> Option<ImageSurface> {
        let [w, h] = self.size;
        let stride = cairo::Format::ARgb32.stride_for_width(w as u32).ok()?;
        ImageSurface::create_for_data(self.pixels.clone(), cairo::Format::ARgb32, w, h, stride).ok()
    }
}
type Gallery = HashMap<(String, [i32; 2]), Option<Arc<Art>>>;
static GALLERY: LazyLock<Mutex<Gallery>> = LazyLock::new(Default::default);
/// The picture file at `path`, within `size` pixels and in its own shape.
/// The first call has it loaded in the background, and until that is done,
/// or when it cannot be read, there is none.
pub fn art(path: &str, size: [i32; 2]) -> Option<Arc<Art>> {
    static LOADER: LazyLock<Sender<(String, [i32; 2])>> = LazyLock::new(|| {
        let (tell, wanted) = channel::<(String, [i32; 2])>();
        std::thread::spawn(move || {
            for (path, [w, h]) in wanted {
                let art = gdk_pixbuf::Pixbuf::from_file_at_scale(&path, w, h, true)
                    .ok()
                    .and_then(convert)
                    .and_then(|s| {
                        Some(Arc::new(Art {
                            path: path.clone(),
                            size: [s.width(), s.height()],
                            pixels: s.take_data().ok()?.to_vec(),
                        }))
                    });
                GALLERY.lock().unwrap().insert((path, [w, h]), art);
            }
        });
        tell
    });
    if path.is_empty() {
        return None;
    }
    match GALLERY.lock().unwrap().entry((path.to_owned(), size)) {
        Entry::Occupied(known) => known.get().clone(),
        Entry::Vacant(new) => {
            let _ = LOADER.send(new.key().clone());
            new.insert(None).clone()
        }
    }
}
/// Wait until `art` has a picture, for a test's pictures.
#[cfg(test)]
pub fn wait(path: &str, size: [i32; 2]) {
    for _ in 0..500 {
        if art(path, size).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10))
    }
    panic!("{path} did not load")
}

fn convert(p: gdk_pixbuf::Pixbuf) -> Option<ImageSurface> {
    let (w, h) = (p.width(), p.height());
    let mut s = ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    let bytes = p.read_pixel_bytes();
    let mut data = s.data().ok()?;
    for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let src = &bytes[(i / w as usize) * p.rowstride() as usize
            + (i % w as usize) * p.n_channels() as usize..];
        let a = if p.has_alpha() { src[3] } else { 255 };
        let ch = |v: u8| (v as u16 * a as u16 / 255) as u8;
        pixel.copy_from_slice(&[ch(src[2]), ch(src[1]), ch(src[0]), a]);
    }
    drop(data);
    Some(s)
}
pub fn preview(name: &str, bytes: &[u8]) -> Option<ImageSurface> {
    CACHE.with_borrow_mut(|cache| {
        cache
            .entry(format!("preview/{name}"))
            .or_insert_with(|| {
                use gdk_pixbuf::{PixbufLoader, prelude::*};
                let loader = PixbufLoader::new();
                loader.write(bytes).ok()?;
                loader.close().ok()?;
                convert(loader.pixbuf()?)
            })
            .clone()
    })
}

/// Register the shell's typeface, and the one for code, for this process only.
pub fn register_font() {
    #[link(name = "fontconfig")]
    unsafe extern "C" {
        fn FcConfigGetCurrent() -> *mut std::ffi::c_void;
        fn FcConfigAppFontAddFile(config: *mut std::ffi::c_void, path: *const u8) -> i32;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for file in ["gsf", "gsc", "gsc-italic"] {
            let path = crate::files::at(&format!("assets/{file}.woff2")).into_os_string();
            let path = std::ffi::CString::new(path.into_encoded_bytes()).unwrap_or_default();
            // Fontconfig copies the filename. The current config is owned by the library.
            if unsafe { FcConfigAppFontAddFile(FcConfigGetCurrent(), path.as_ptr().cast()) } == 0 {
                eprintln!("the font {file} is unavailable, using the system's")
            }
        }
    })
}
