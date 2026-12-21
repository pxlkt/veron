//! Where an app's icon is, by the rules of the desktop's icon themes: in the
//! theme the user has, in those that one builds on, in hicolor, where apps
//! put their own, and last where icons of no theme are.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
const ENDINGS: [&str; 3] = ["png", "svg", "xpm"];
/// Every theme builds on this one.
const BASE: &str = "hicolor";

/// A folder of icons, and the sizes it is good for.
#[derive(Debug, Clone, PartialEq)]
struct Shelf {
    path: PathBuf,
    sizes: [f32; 2],
}
impl Shelf {
    /// How badly its icons do at this size: not at all, too large by so much,
    /// or worse, too small.
    fn misfit(&self, size: f32) -> (bool, f32) {
        let [least, most] = self.sizes;
        (most < size, (least - size).max(size - most).max(0.))
    }
}
pub struct Themes {
    /// The shelves of one theme after another, each by how well they fit.
    themes: Vec<Vec<Shelf>>,
    loose: Vec<PathBuf>,
}
impl Themes {
    /// The user's, for icons this large.
    pub fn new(size: f32) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let home = home.unwrap_or_default();
        let bases: Vec<_> = (std::iter::once(home.join(".icons")))
            .chain(data().into_iter().map(|d| d.join("icons")))
            .collect();
        let chosen = chosen(&config(&home));
        let mut themes = Self::of(&bases, chosen.as_deref(), size);
        themes.loose.push("/usr/share/pixmaps".into());
        themes
    }
    fn of(bases: &[PathBuf], chosen: Option<&str>, size: f32) -> Self {
        // Veron is dark, whatever the desktop outside is.
        let dark = chosen.map(|name| format!("{name}-dark"));
        let dark = dark.filter(|name| bases.iter().any(|b| b.join(name).is_dir()));
        let mut names: Vec<String> = dark.into_iter().collect();
        names.extend(chosen.map(Into::into));
        let mut themes = vec![];
        let mut at = 0;
        loop {
            let last = at >= names.len();
            let name = if last { BASE.into() } else { names[at].clone() };
            let (mut shelves, parents) = theme(bases, &name);
            // Those that fit as well stay as the theme has them.
            shelves.sort_by(|a, b| {
                let (a, b) = (a.misfit(size), b.misfit(size));
                a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
            });
            themes.push(shelves);
            if last {
                break;
            }
            for parent in parents {
                if parent != BASE && !names.contains(&parent) {
                    names.push(parent)
                }
            }
            at += 1
        }
        Self {
            themes,
            loose: bases.to_vec(),
        }
    }
    /// The best file there is for the icon called this.
    pub fn find(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() || name.contains(['/', '\0']) {
            return None;
        }
        // Some entries name the file rather than the icon.
        let ending = ENDINGS
            .iter()
            .find_map(|e| name.strip_suffix(&format!(".{e}")));
        let shelves = self.themes.iter().flatten().map(|s| &s.path);
        let places: Vec<_> = shelves.chain(&self.loose).collect();
        std::iter::once(name).chain(ending).find_map(|name| {
            places.iter().find_map(|place| {
                let mut files = ENDINGS.iter().map(|e| place.join(format!("{name}.{e}")));
                files.find(|f| f.is_file())
            })
        })
    }
}
/// Where apps are installed, the user's own place first.
pub fn data() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let home = home.unwrap_or_default();
    let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let own = own.unwrap_or_else(|| home.join(".local/share"));
    let shared = std::env::var_os("XDG_DATA_DIRS").unwrap_or_default();
    let mut all = vec![own.clone()];
    // A service may be told of fewer places than there are.
    let usual = [
        own.join("flatpak/exports/share"),
        "/var/lib/flatpak/exports/share".into(),
        "/usr/local/share".into(),
        "/usr/share".into(),
    ];
    for place in std::env::split_paths(&shared).chain(usual) {
        if place.is_absolute() && !all.contains(&place) {
            all.push(place)
        }
    }
    all
}
/// Where the desktop's settings are, those that count most first.
fn config(home: &Path) -> Vec<PathBuf> {
    let own = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let own = own.unwrap_or_else(|| home.join(".config"));
    vec![own.clone(), own.join("kdedefaults"), "/etc/xdg".into()]
}
/// The theme picked in KDE's settings, or in GTK's.
fn chosen(config: &[PathBuf]) -> Option<String> {
    let look = |file: &str, group: &str, key: &str| {
        config.iter().find_map(|place| {
            let text = std::fs::read_to_string(place.join(file)).ok()?;
            read(&text).get(group)?.get(key).cloned()
        })
    };
    look("kdeglobals", "Icons", "Theme")
        .or_else(|| look("gtk-4.0/settings.ini", "Settings", "gtk-icon-theme-name"))
        .or_else(|| look("gtk-3.0/settings.ini", "Settings", "gtk-icon-theme-name"))
}
type Groups = HashMap<String, HashMap<String, String>>;
fn read(text: &str) -> Groups {
    let mut groups = Groups::new();
    let mut group = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = name.into()
        } else if let Some((key, value)) = line.split_once('=')
            && !line.starts_with('#')
        {
            let entries = groups.entry(group.clone()).or_default();
            entries.insert(key.trim().into(), value.trim().into());
        }
    }
    groups
}
/// The folders a theme has, wherever parts of it are, and what it builds on.
fn theme(bases: &[PathBuf], name: &str) -> (Vec<Shelf>, Vec<String>) {
    let index = bases.iter().find_map(|base| {
        let text = std::fs::read_to_string(base.join(name).join("index.theme"));
        Some(read(&text.ok()?))
    });
    let index = index.unwrap_or_default();
    let list = |key: &str| -> Vec<String> {
        let line = index.get("Icon Theme").and_then(|g| g.get(key));
        let names = line.into_iter().flat_map(|l| l.split(','));
        names.map(|n| n.trim().into()).collect()
    };
    let mut shelves = vec![];
    for folder in [list("Directories"), list("ScaledDirectories")].concat() {
        let Some(group) = index.get(&folder) else {
            continue;
        };
        let number = |key: &str| group.get(key)?.parse::<f32>().ok();
        let scale = number("Scale").unwrap_or(1.);
        let Some(size) = number("Size") else {
            continue;
        };
        let sizes = match group.get("Type").map(String::as_str) {
            Some("Fixed") => [size; 2],
            Some("Scalable") => [
                number("MinSize").unwrap_or(size),
                number("MaxSize").unwrap_or(size),
            ],
            _ => {
                let near = number("Threshold").unwrap_or(2.);
                [size - near, size + near]
            }
        };
        let sizes = sizes.map(|v| v * scale);
        let paths = bases.iter().map(|base| base.join(name).join(&folder));
        shelves.extend((paths.filter(|p| p.is_dir())).map(|path| Shelf { path, sizes }))
    }
    (shelves, list("Inherits"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_icon_is_found_where_it_is_and_fits_best() -> anyhow::Result<()> {
        let folder = std::env::temp_dir().join(format!("veron-icons-{}", std::process::id()));
        let folder = scopeguard::guard(folder, |f| drop(std::fs::remove_dir_all(f)));
        let bases = ["own", "shared"].map(|b| folder.join(b));
        let put = |path: &str| -> anyhow::Result<PathBuf> {
            let path = folder.join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(&path, "")?;
            Ok(path)
        };
        let index = |name: &str, text: &str| -> anyhow::Result<()> {
            Ok(std::fs::write(
                put(&format!("shared/{name}/index.theme"))?,
                text,
            )?)
        };
        index(
            "hicolor",
            "[Icon Theme]\nDirectories=16x16/apps,48x48/apps,64x64/apps,512x512/apps\n\
             [16x16/apps]\nSize=16\n[48x48/apps]\nSize=48\n[64x64/apps]\nSize=64\n\
             [512x512/apps]\nSize=512\nType=Threshold\n",
        )?;
        index(
            "chosen",
            "[Icon Theme]\nInherits=parent,hicolor\nDirectories=apps/48\n\
             [apps/48]\nSize=48\nType=Scalable\nMinSize=48\nMaxSize=256\n",
        )?;
        index(
            "parent",
            "[Icon Theme]\nInherits=chosen\nDirectories=apps\n[apps]\nSize=22\nType=Fixed\n",
        )?;
        index(
            "chosen-dark",
            "[Icon Theme]\nDirectories=apps\n[apps]\nSize=48\n",
        )?;
        put("shared/chosen/apps/48/bug.svg")?;
        let dark = put("shared/chosen-dark/apps/bug.svg")?;
        // Only at a size nothing asks for, and in the user's own place.
        let large = put("own/hicolor/512x512/apps/paperboard.png")?;
        put("shared/hicolor/16x16/apps/both.png")?;
        put("shared/hicolor/48x48/apps/both.png")?;
        let fitting = put("shared/hicolor/64x64/apps/both.png")?;
        let themed = put("shared/chosen/apps/48/monitor.svg")?;
        put("shared/hicolor/64x64/apps/monitor.png")?;
        let inherited = put("shared/parent/apps/settings.svg")?;
        let loose = put("shared/loose.png")?;
        let themes = Themes::of(&bases, Some("chosen"), 52.);
        for (name, file) in [
            ("paperboard", Some(&large)),
            ("both", Some(&fitting)),
            ("monitor", Some(&themed)),
            ("settings", Some(&inherited)),
            ("bug", Some(&dark)),
            ("loose", Some(&loose)),
            ("loose.png", Some(&loose)),
            ("nothing", None),
            ("", None),
            ("../shared/loose", None),
        ] {
            assert_eq!(themes.find(name).as_ref(), file, "{name}")
        }
        // Without a theme there are still the apps' own.
        let plain = Themes::of(&bases, None, 52.);
        assert_eq!(plain.find("paperboard"), Some(large));
        assert_eq!(plain.find("settings"), None);
        Ok(())
    }
}
