//! Where veron's own files are, installed or in a checkout, and the user's.
use anyhow::Result;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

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
/// One of the user's settings, under `~/.config/veron`, or its place under
/// `XDG_CONFIG_HOME`.
pub fn config(name: &str) -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let config = var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(var("HOME")?).join(".config")))?;
    Some(config.join("veron").join(name))
}
/// Keep a setting. It is written aside and renamed, so a crash never leaves
/// half of it.
pub fn save(path: &Path, value: &impl serde::Serialize) {
    let write = || -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?
        }
        let aside = path.with_extension("json.new");
        std::fs::write(&aside, serde_json::to_vec_pretty(value)?)?;
        Ok(std::fs::rename(aside, path)?)
    };
    if let Err(e) = write() {
        eprintln!("settings: {}: {e}", path.display())
    }
}
/// Something of the user's, under `~/.local/share/veron`, or its place under
/// `XDG_DATA_HOME`.
pub fn user(name: &str) -> PathBuf {
    under("XDG_DATA_HOME", ".local/share").join(name)
}
/// Veron's own folder in the one this variable names, or else in this one of
/// the user's.
fn under(variable: &str, usual: &str) -> PathBuf {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let dir = var(variable).map_or_else(
        || PathBuf::from(var("HOME").unwrap_or_default()).join(usual),
        PathBuf::from,
    );
    dir.join("veron")
}
/// Something that can be made again, under `~/.cache/veron`, or its place
/// under `XDG_CACHE_HOME`.
pub fn cache(name: &str) -> PathBuf {
    under("XDG_CACHE_HOME", ".cache").join(name)
}
