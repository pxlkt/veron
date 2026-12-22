//! What people look like. An avatar is a folder with avatar.json in it, a
//! body and what it wears; docs/AVATARS.md is for whoever makes one. `closet`
//! has the ones there are, `rig` is one as it is dressed, and `figure` moves
//! it, with `gait` for how it walks. The browser has the same in web/src/avatar.
pub mod closet;
pub mod dressed;
pub mod figure;
pub mod folder;
pub mod gait;
pub mod hold;
pub mod model;
pub mod photo;
pub mod rig;
pub mod turn;
use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use folder::{FILE, Folder, LARGEST};
use model::Model;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

/// The files of an avatar, by name, each with the SHA-256 of what is in it.
/// That is how a lobby knows them: nobody finds one who was not told of it,
/// and nobody passes off another as it.
pub type Parts = BTreeMap<String, String>;
/// How someone looks: their avatar and what they have on. Without an avatar
/// they are a Tworpian, and without anything a grey one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub parts: Arc<Parts>,
    pub worn: Vec<String>,
    /// The expression they have chosen, by its id.
    pub expression: Option<String>,
}
/// More files than this no avatar has.
const FILES: usize = 256;
impl Look {
    /// Whether it could be one: this comes from strangers.
    pub fn sound(&self) -> bool {
        let short = |id: &String| folder::is_file(id);
        let part = |(name, sum): (&String, &String)| folder::is_file(name) && is_sum(sum);
        self.parts.len() <= FILES
            && self.worn.len() <= FILES
            && self.parts.iter().all(part)
            && self.worn.iter().chain(&self.expression).all(short)
    }
}
pub fn sum(bytes: &[u8]) -> String {
    use gdk_pixbuf::glib::{Checksum, ChecksumType};
    let mut sum = Checksum::new(ChecksumType::Sha256).expect("glib has SHA-256");
    sum.update(bytes);
    sum.string().expect("a sum")
}
pub fn is_sum(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
/// Gets the file with this sum from wherever it is, and waits for it.
pub type Fetch = Arc<dyn Fn(&str) -> Result<Bytes> + Send + Sync>;

macro_rules! tworpian {
    ($($name:literal)*) => {
        [$(($name, include_bytes!(concat!("../../assets/avatars/tworpian/", $name)))),*]
    };
}
/// Everything the Tworpian's avatar.json names.
const TWORPIAN_FILES: [(&str, &[u8]); 13] = tworpian![
    "body.glb" "captain-hat.glb" "wizard-hat.glb" "bow.glb" "streak.glb" "beanie.glb" "santa-hat.glb"
    "crown.glb" "halo.glb" "headphones.glb" "glasses.glb" "flower.glb" "glitter.glb"
];

/// One avatar, with those of its files that have been needed so far.
pub struct Avatar {
    /// What it is called here: its folder's name, or nothing for the Tworpian.
    pub key: String,
    /// The same for the same files, wherever they are.
    pub id: String,
    pub folder: Folder,
    pub parts: Arc<Parts>,
    got: Mutex<HashMap<String, Bytes>>,
    fetch: Option<Fetch>,
}
impl Avatar {
    fn new(key: &str, folder: Folder, parts: Arc<Parts>, got: HashMap<String, Bytes>) -> Self {
        let all: String = parts
            .iter()
            .map(|(name, sum)| format!("{name} {sum}\n"))
            .collect();
        Self {
            key: key.into(),
            id: sum(all.as_bytes()),
            folder,
            parts,
            got: Mutex::new(got),
            fetch: None,
        }
    }
    /// Everything avatar.json names, from a folder.
    pub fn open(key: &str, at: &Path) -> Result<Self> {
        let read = |name: &str| -> Result<Bytes> {
            let path = at.join(name);
            let size = std::fs::metadata(&path)
                .with_context(|| name.to_string())?
                .len();
            ensure!(size <= LARGEST, "{name} is over {} MB", LARGEST >> 20);
            Ok(std::fs::read(&path)
                .with_context(|| name.to_string())?
                .into())
        };
        let json = read(FILE)?;
        let folder = Folder::read(&json).context(FILE)?;
        let mut got = HashMap::from([(FILE.to_string(), json)]);
        for name in folder.files() {
            got.insert(name.into(), read(name)?);
        }
        ensure!(got.len() <= FILES, "it has more than {FILES} files");
        let parts = got
            .iter()
            .map(|(name, bytes)| (name.clone(), sum(bytes)))
            .collect();
        Ok(Self::new(key, folder, Arc::new(parts), got))
    }
    /// What everyone is who has chosen nothing, in any of its colors. Every
    /// Veron has it, so it is never sent.
    pub fn tworpian() -> Arc<Self> {
        static TWORPIAN: LazyLock<Arc<Avatar>> = LazyLock::new(|| {
            let json = include_bytes!("../../assets/avatars/tworpian/avatar.json");
            let folder = Folder::read(json).expect("the Tworpian's avatar.json");
            let got = TWORPIAN_FILES.map(|(name, file)| (name.into(), Bytes::from_static(file)));
            let mut avatar = Avatar::new("", folder, Arc::default(), HashMap::from(got));
            // It has no parts to tell it by, and its pictures are kept.
            avatar.id = sum(json);
            Arc::new(avatar)
        });
        TWORPIAN.clone()
    }
    /// Someone else's, whose files come as they are needed.
    pub fn of(parts: &Arc<Parts>, fetch: Fetch) -> Result<Self> {
        let json = fetch(parts.get(FILE).context("it has no avatar.json")?)?;
        let folder = Folder::read(&json).context(FILE)?;
        let got = HashMap::from([(FILE.to_string(), json)]);
        Ok(Self {
            fetch: Some(fetch),
            ..Self::new("", folder, parts.clone(), got)
        })
    }
    /// Whether its files are the lobby's, and need not be brought there.
    pub fn is_theirs(&self) -> bool {
        self.fetch.is_some()
    }
    pub fn get(&self, name: &str) -> Result<Bytes> {
        let got = || self.got.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(bytes) = got().get(name) {
            return Ok(bytes.clone());
        }
        let known = self.fetch.as_ref().zip(self.parts.get(name));
        let (fetch, sum) = known.with_context(|| format!("{name} is not there"))?;
        let bytes = fetch(sum).with_context(|| name.to_string())?;
        got().insert(name.into(), bytes.clone());
        Ok(bytes)
    }
    /// The body's model and those that are worn.
    pub fn models(&self, worn: &[String]) -> Result<HashMap<String, Arc<Model>>> {
        let items = self.folder.seen(worn).into_iter();
        let names = [&self.folder.model]
            .into_iter()
            .chain(items.filter_map(|i| i.model.as_ref()));
        names
            .map(|name| {
                let model = model::read(&self.get(name)?).with_context(|| name.clone())?;
                Ok((name.clone(), Arc::new(model)))
            })
            .collect()
    }
}
#[cfg(test)]
pub mod tests;
