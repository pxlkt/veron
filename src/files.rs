//! Where veron's own files are, installed or in a checkout, and the user's.
use std::{path::PathBuf, sync::OnceLock};

/// One of the files veron comes with, by its path in the repository. An
/// installed `bin/veron` has them in `share/veron` beside `bin`; one built in
/// a checkout uses the checkout's.
pub fn at(name: &str) -> PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let installed = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.parent()?.join("share/veron")))
            .filter(|dir| dir.is_dir());
        installed.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())
    })
    .join(name)
}
/// Something of the user's, under `~/.local/share/veron`, or its place under
/// `XDG_DATA_HOME`.
pub fn user(name: &str) -> PathBuf {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let data = var("XDG_DATA_HOME").map_or_else(
        || PathBuf::from(var("HOME").unwrap_or_default()).join(".local/share"),
        PathBuf::from,
    );
    data.join("veron").join(name)
}
