//! The avatars there are to wear and what each has on. They are the folders
//! in `~/.local/share/veron/avatars`, and before them the Tworpian that Veron
//! comes with. After them come those a lobby's host has sent, for as long as
//! the lobby lasts: they are somebody else's, and are not kept.
use super::{Avatar, Fetch, Look};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, SystemTime},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The avatar they wear, by its key.
    avatar: String,
    /// What each avatar has on, once they have chosen it.
    worn: BTreeMap<String, Vec<String>>,
}
/// What is in the folders, by its path: how large it is and how old.
type Marks = BTreeMap<PathBuf, (u64, Option<SystemTime>)>;
type Found = (Vec<Arc<Avatar>>, Vec<String>, Marks);
/// Folders that have changed are read once they have not for this long, as
/// something may still be on its way into them.
const SETTLES: Duration = Duration::from_millis(600);
/// How many avatars a host can send, and what their keys begin with, which no
/// folder's name does.
const LENT: usize = 8;
const FROM: &str = "lent/";
type Lent = (Arc<Avatar>, Vec<String>, String);
pub struct Closet {
    /// The Tworpian, the user's own by their names, and those they were sent.
    pub avatars: Vec<Arc<Avatar>>,
    /// Which folders are no avatars, and why.
    pub troubles: Vec<String>,
    kept: Kept,
    /// The one they were sent that they wear, and what those have on.
    lent: Option<String>,
    tried: BTreeMap<String, Vec<String>>,
    sent: Vec<mpsc::Receiver<Lent>>,
    path: Option<PathBuf>,
    dir: Option<PathBuf>,
    marks: Marks,
    coming: Option<mpsc::Receiver<Found>>,
    /// The expression they have now. It is not kept.
    pub expression: Option<String>,
    /// Who has just sent them which avatar, until they look.
    pub news: Option<String>,
}
impl Default for Closet {
    fn default() -> Self {
        Self {
            avatars: vec![Avatar::tworpian()],
            troubles: vec![],
            kept: Kept::default(),
            lent: None,
            tried: BTreeMap::new(),
            sent: vec![],
            path: None,
            dir: None,
            marks: Marks::new(),
            coming: None,
            expression: None,
            news: None,
        }
    }
}
fn is_lent(avatar: &Avatar) -> bool {
    avatar.key.starts_with(FROM)
}
/// Whether there is a body in it that can be moved, with this on.
fn sound(avatar: &Avatar, worn: &[String]) -> anyhow::Result<()> {
    super::rig::Rig::new(&avatar.folder, &avatar.models(worn)?, worn)?;
    Ok(())
}
fn marks(dir: &Path) -> Marks {
    let within = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    let folders = within(dir).map(|e| e.path()).filter(|p| p.is_dir());
    folders
        .flat_map(|folder| {
            let files: Vec<_> = within(&folder).map(|e| e.path()).collect();
            files.into_iter().chain([folder])
        })
        .filter_map(|path| {
            let about = std::fs::metadata(&path).ok()?;
            Some((path, (about.len(), about.modified().ok())))
        })
        .collect()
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
        let known = self.marks.clone();
        std::thread::spawn(move || {
            let marks = marks(&dir);
            if marks == known {
                return;
            }
            if !known.is_empty() {
                std::thread::sleep(SETTLES);
                if self::marks(&dir) != marks {
                    return;
                }
            }
            let (avatars, troubles) = find(&dir);
            let _ = tell.send((avatars, troubles, marks));
        });
    }
    /// The user's folder for avatars, which is there from now on.
    pub fn dir(&self) -> Option<&Path> {
        let dir = self.dir.as_deref()?;
        std::fs::create_dir_all(dir).ok()?;
        Some(dir)
    }
    pub fn update(&mut self) {
        let mut arrived = vec![];
        self.sent.retain(|coming| match coming.try_recv() {
            Ok(lent) => {
                arrived.push(lent);
                false
            }
            Err(e) => e == mpsc::TryRecvError::Empty,
        });
        for lent in arrived {
            self.take(lent)
        }
        match self.coming.as_ref().map(|c| c.try_recv()) {
            Some(Ok((found, troubles, marks))) => {
                self.coming = None;
                (self.troubles, self.marks) = (troubles, marks);
                // One that is as it was stays the same.
                let known = std::mem::take(&mut self.avatars);
                let lent = known.iter().filter(|a| is_lent(a)).cloned();
                self.avatars = ([Avatar::tworpian()].into_iter())
                    .chain(found)
                    .chain(lent)
                    .collect();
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
    /// Someone called `from` has sent them this one, whose files come from
    /// `fetch`.
    pub fn lend(&mut self, look: Look, fetch: Fetch, from: &str) {
        let lent = self.avatars.iter().filter(|a| is_lent(a)).count();
        if !look.sound() || look.parts.is_empty() || lent + self.sent.len() >= LENT {
            return;
        }
        let (tell, coming) = mpsc::channel();
        self.sent.push(coming);
        let from = from.to_string();
        std::thread::spawn(move || {
            let open = || -> anyhow::Result<Avatar> {
                let mut avatar = Avatar::of(&look.parts, fetch)?;
                avatar.key = format!("{FROM}{}", avatar.id);
                sound(&avatar, &look.worn)?;
                Ok(avatar)
            };
            match open() {
                Ok(avatar) => drop(tell.send((Arc::new(avatar), look.worn, from))),
                Err(e) => eprintln!("the avatar that was sent: {e:#}"),
            }
        });
    }
    /// Who has chosen none has it on at once.
    fn take(&mut self, (avatar, worn, from): Lent) {
        self.news = Some(format!("{from} sent you {}", avatar.folder.name));
        if self.avatars.iter().any(|a| a.key == avatar.key) {
            return;
        }
        self.tried.insert(avatar.key.clone(), worn);
        let plain = self.avatar().key.is_empty() && self.worn() == self.avatar().folder.outfit();
        if plain {
            self.lent = Some(avatar.key.clone())
        }
        self.avatars.push(avatar)
    }
    /// The lobby is over, and with it what its host has sent.
    pub fn give_back(&mut self) {
        self.sent.clear();
        self.tried.clear();
        self.news = None;
        if self.lent.take().is_some() {
            self.expression = None
        }
        self.avatars.retain(|a| !is_lent(a))
    }
    /// The one they wear.
    pub fn avatar(&self) -> &Arc<Avatar> {
        let key = self.lent.as_ref().unwrap_or(&self.kept.avatar);
        let chosen = self.avatars.iter().find(|a| a.key == *key);
        chosen.unwrap_or(&self.avatars[0])
    }
    /// What it has on.
    pub fn worn(&self) -> Vec<String> {
        self.on(self.avatar())
    }
    fn on(&self, avatar: &Avatar) -> Vec<String> {
        let chosen = self.tried.get(&avatar.key);
        match chosen.or_else(|| self.kept.worn.get(&avatar.key)) {
            Some(worn) => avatar.folder.settle(worn.clone()),
            None => avatar.folder.outfit(),
        }
    }
    /// The same, as others are told.
    pub fn shown(&self) -> Look {
        Look {
            expression: self.expression.clone(),
            ..self.look_of(self.avatar())
        }
    }
    /// One of theirs, with what it has on.
    pub fn look_of(&self, avatar: &Avatar) -> Look {
        Look {
            parts: avatar.parts.clone(),
            worn: self.on(avatar),
            expression: None,
        }
    }
    pub fn choose(&mut self, i: usize) {
        let Some(avatar) = self.avatars.get(i).cloned() else {
            return;
        };
        self.expression = None;
        self.lent = is_lent(&avatar).then(|| avatar.key.clone());
        if self.lent.is_none() {
            self.kept.avatar = avatar.key.clone();
            self.save()
        }
    }
    /// Put the item with this place in the wardrobe on, or take it off.
    pub fn toggle(&mut self, item: usize) {
        let avatar = self.avatar().clone();
        if let Some(item) = avatar.folder.wardrobe.get(item) {
            self.wear(avatar.folder.toggle(&self.worn(), &item.id))
        }
    }
    /// Have all clothes of the outfit with this place on and no others, or
    /// take off those of it that are.
    pub fn change(&mut self, outfit: usize, on: bool) {
        let avatar = self.avatar().clone();
        let folder = &avatar.folder;
        if let Some(outfit) = folder.outfits().get(outfit) {
            let worn = self.worn();
            self.wear(if on {
                folder.change(&worn, Some(outfit))
            } else {
                folder.without(&worn, outfit)
            })
        }
    }
    fn wear(&mut self, worn: Vec<String>) {
        let key = self.avatar().key.clone();
        if key.starts_with(FROM) {
            self.tried.insert(key, worn);
        } else {
            self.kept.worn.insert(key, worn);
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
fn find(dir: &Path) -> (Vec<Arc<Avatar>>, Vec<String>) {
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
            sound(&a, &worn)?;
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
    fn tworpians_have_a_color_and_what_they_like() {
        let avatar = Avatar::tworpian();
        let mut named = avatar.folder.files();
        let mut have = super::super::TWORPIAN_FILES.map(|(name, _)| name);
        named.sort();
        have.sort();
        assert_eq!(named, have);
        let worn = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let press = |on: &[&str], id: &str| {
            let mut now = avatar.folder.toggle(&worn(on), id);
            now.sort();
            now
        };
        assert_eq!(press(&["grey"], "mint"), ["mint"]);
        // Taken off, they are as they come.
        assert_eq!(press(&["mint"], "mint"), ["grey"]);
        assert_eq!(press(&["mint", "bow"], "crown"), ["crown", "mint"]);
        assert_eq!(
            press(&["mint", "crown"], "glasses"),
            ["crown", "glasses", "mint"]
        );
        assert_eq!(press(&["mint", "crown"], "crown"), ["mint"]);
    }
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
        assert_eq!(c.shown().worn, ["grey"]);
        c.choose(1);
        assert_eq!(c.worn(), ["short"]);
        c.toggle(0);
        c.toggle(1);
        let look = load().shown();
        assert_eq!(look.worn, ["tall"]);
        assert!(look.sound() && look.parts.len() == 2);
        // One that was sent is there until it is given back, and what they
        // had chosen is as it was.
        let mut c = load();
        c.toggle(0);
        let files = c.avatar().clone();
        let fetch: Fetch = Arc::new(move |sum| {
            let (name, _) = files.parts.iter().find(|p| p.1 == sum).unwrap();
            files.get(name)
        });
        c.choose(0);
        c.lend(look.clone(), fetch, "Pxl");
        for _ in 0..500 {
            c.update();
            if c.news.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        assert_eq!(c.news.as_deref(), Some("Pxl sent you Fox"));
        assert_eq!((c.avatars.len(), c.shown()), (3, look.clone()));
        c.toggle(1);
        assert_eq!(c.worn(), ["tall", "short"]);
        assert_eq!(load().avatar().key, "");
        c.give_back();
        assert_eq!((c.avatars.len(), &*c.avatar().key), (2, ""));
        c.choose(1);
        assert!(c.worn().is_empty());
        std::fs::remove_dir_all(dir).unwrap()
    }
}
