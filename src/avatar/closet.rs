//! The avatars there are to wear and what each has on. They are the folders
//! in `~/.local/share/veron/avatars`, and before them the Tworpian that Veron
//! comes with.
use super::{Avatar, Look};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The avatar they wear, by its key.
    avatar: String,
    /// What each avatar has on, once they have chosen it.
    worn: BTreeMap<String, Vec<String>>,
}
type Found = (Vec<Arc<Avatar>>, Vec<String>);
pub struct Closet {
    /// The Tworpian, then the user's own by their names.
    pub avatars: Vec<Arc<Avatar>>,
    /// Which folders are no avatars, and why.
    pub troubles: Vec<String>,
    kept: Kept,
    path: Option<PathBuf>,
    dir: Option<PathBuf>,
    coming: Option<mpsc::Receiver<Found>>,
    /// The expression they have now. It is not kept.
    pub expression: Option<String>,
}
impl Default for Closet {
    fn default() -> Self {
        Self {
            avatars: vec![Avatar::tworpian()],
            troubles: vec![],
            kept: Kept::default(),
            path: None,
            dir: None,
            coming: None,
            expression: None,
        }
    }
}
impl Closet {
    /// What they chose is kept at `path`, and their avatars are in `dir`.
    pub fn load(&mut self, path: PathBuf, dir: PathBuf) {
        let read = std::fs::read(&path).ok();
        self.kept = (read.and_then(|v| serde_json::from_slice(&v).ok())).unwrap_or_default();
        (self.path, self.dir) = (Some(path), Some(dir));
        self.look()
    }
    /// Look through the folders again, for what has come or changed.
    pub fn look(&mut self) {
        let (Some(dir), None) = (self.dir.clone(), &self.coming) else {
            return;
        };
        let (tell, coming) = mpsc::channel();
        self.coming = Some(coming);
        std::thread::spawn(move || drop(tell.send(find(&dir))));
    }
    pub fn update(&mut self) {
        match self.coming.as_ref().map(|c| c.try_recv()) {
            Some(Ok((found, troubles))) => {
                self.coming = None;
                self.troubles = troubles;
                // One that is as it was stays the same.
                let known = std::mem::take(&mut self.avatars);
                self.avatars = [Avatar::tworpian()].into_iter().chain(found).collect();
                for a in &mut self.avatars {
                    if let Some(same) = known.iter().find(|k| k.key == a.key && k.id == a.id) {
                        *a = same.clone()
                    }
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.coming = None,
            _ => {}
        }
    }
    /// The one they wear.
    pub fn avatar(&self) -> &Arc<Avatar> {
        let kept = self.avatars.iter().find(|a| a.key == self.kept.avatar);
        kept.unwrap_or(&self.avatars[0])
    }
    /// What it has on.
    pub fn worn(&self) -> Vec<String> {
        let avatar = self.avatar();
        match self.kept.worn.get(&avatar.key) {
            Some(worn) => avatar.folder.settle(worn.clone()),
            None => avatar.folder.outfit(),
        }
    }
    /// The same, as others are told.
    pub fn shown(&self) -> Look {
        let avatar = self.avatar();
        if avatar.parts.is_empty() {
            return Look {
                expression: self.expression.clone(),
                ..Look::default()
            };
        }
        Look {
            parts: avatar.parts.clone(),
            worn: self.worn(),
            expression: self.expression.clone(),
        }
    }
    pub fn choose(&mut self, i: usize) {
        if let Some(avatar) = self.avatars.get(i) {
            self.kept.avatar = avatar.key.clone();
            self.expression = None;
            self.save()
        }
    }
    /// Put the item with this place in the wardrobe on, or take it off.
    pub fn toggle(&mut self, item: usize) {
        let avatar = self.avatar().clone();
        if let Some(item) = avatar.folder.wardrobe.get(item) {
            let worn = avatar.folder.toggle(&self.worn(), &item.id);
            self.kept.worn.insert(avatar.key.clone(), worn);
            self.save()
        }
    }
    /// Have the expression with this place, or none if they have it.
    pub fn express(&mut self, i: usize) {
        let id = self
            .avatar()
            .folder
            .face
            .expressions
            .get(i)
            .map(|e| e.id.clone());
        self.expression = id.filter(|id| self.expression.as_ref() != Some(id))
    }
    fn save(&self) {
        if let Some(path) = &self.path {
            crate::files::save(path, &self.kept)
        }
    }
}
fn find(dir: &Path) -> Found {
    let (mut avatars, mut troubles) = (vec![], vec![]);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (at, key) = (
            entry.path(),
            entry.file_name().to_string_lossy().into_owned(),
        );
        if key.starts_with('.') || !at.is_dir() {
            continue;
        }
        // Its body is read too, so that what is wrong with it is known now.
        let read = Avatar::open(&key, &at).and_then(|a| {
            let worn = a
                .folder
                .wardrobe
                .iter()
                .map(|i| i.id.clone())
                .collect::<Vec<_>>();
            super::rig::Rig::new(&a.folder, &a.models(&worn)?, &worn)?;
            Ok(a)
        });
        match read {
            Ok(avatar) => avatars.push(Arc::new(avatar)),
            Err(e) => {
                eprintln!("avatar {key}: {e:#}");
                troubles.push(format!("{key}: {e:#}"))
            }
        }
    }
    avatars.sort_by_key(|a| a.folder.name.to_lowercase());
    troubles.sort();
    (avatars, troubles)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_worn_is_kept_and_what_is_broken_is_told() {
        let dir = std::env::temp_dir().join(format!("veron-closet-{}", std::process::id()));
        let of = |name: &str| dir.join("avatars").join(name);
        for name in ["fox", "broken"] {
            std::fs::create_dir_all(of(name)).unwrap()
        }
        let mut json: serde_json::Value =
            serde_json::from_slice(include_bytes!("../../assets/avatars/tworpian/avatar.json"))
                .unwrap();
        json["name"] = "Fox".into();
        json["wardrobe"] = serde_json::json!([
            { "id": "tall", "name": "Tall", "kind": "toggle" },
            { "id": "short", "name": "Short", "kind": "toggle", "on": true },
        ]);
        std::fs::write(of("fox").join("avatar.json"), json.to_string()).unwrap();
        let body = include_bytes!("../../assets/avatars/tworpian/body.glb");
        std::fs::write(of("fox").join("body.glb"), body).unwrap();
        std::fs::write(of("broken").join("avatar.json"), "{}").unwrap();
        let load = || {
            let mut c = Closet::default();
            c.load(dir.join("avatar.json"), dir.join("avatars"));
            for _ in 0..500 {
                c.update();
                if c.coming.is_none() {
                    return c;
                }
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            panic!("the folders were not read")
        };
        let mut c = load();
        assert_eq!(c.avatars.len(), 2);
        assert!(c.troubles.len() == 1 && c.troubles[0].starts_with("broken: "));
        assert!(c.avatar().key.is_empty() && c.shown().parts.is_empty());
        c.choose(1);
        assert_eq!(c.worn(), ["short"]);
        c.toggle(0);
        c.toggle(1);
        let look = load().shown();
        assert_eq!(look.worn, ["tall"]);
        assert!(look.sound() && look.parts.len() == 2);
        std::fs::remove_dir_all(dir).unwrap()
    }
}
