//! What each item's passives and actives do, with the numbers. Data Dragon's
//! descriptions leave out every number the game works out ("deals bonus
//! physical damage"); CommunityDragon fills them in from the game's own files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The game's numbers can change within a patch, and right after one the file
/// can still hold the old ones.
const KEEP_SECS: u64 = 24 * 3600;

const URL: &str = "https://raw.communitydragon.org/latest/cdragon/items/en_us.json";

#[derive(serde::Deserialize)]
struct File {
    items: Vec<Item>,
}

#[derive(serde::Deserialize)]
struct Item {
    id: i64,
    #[serde(default)]
    markup: String,
}

/// The texts by item id, out of the 1 MB file.
fn parse(body: &str) -> Result<HashMap<i64, String>, String> {
    let file: File = serde_json::from_str(body).map_err(|e| format!("item texts: {}", e))?;
    Ok(file.items.into_iter().filter(|i| !i.markup.is_empty()).map(|i| (i.id, i.markup)).collect())
}

/// The texts as last downloaded, kept so that not every start needs them again.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    patch: String,
    /// Seconds since 1970.
    at: u64,
    texts: HashMap<i64, String>,
}

impl Saved {
    fn read(file: &Path, patch: &str) -> Option<Saved> {
        let saved: Saved = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
        (saved.patch == patch && !saved.texts.is_empty()).then_some(saved)
    }

    /// Written beside it first: a half-written file would be read next time.
    fn write(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() { std::fs::create_dir_all(dir)?; }
        let part = file.with_extension("part");
        std::fs::write(&part, serde_json::to_string(self)?)?;
        std::fs::rename(&part, file)
    }

    /// A clock set back makes `at` lie ahead; that is not fresh either.
    fn fresh(&self, now: u64) -> bool {
        now.checked_sub(self.at).is_some_and(|age| age < KEEP_SECS)
    }
}

/// The texts for this patch: the saved ones for a day, then downloaded again.
/// Without internet the saved ones serve on, but never those of another patch.
pub async fn get(file: Option<PathBuf>, patch: &str) -> Result<HashMap<i64, String>, String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let saved = file.as_deref().and_then(|f| Saved::read(f, patch));
    if let Some(s) = saved.as_ref().filter(|s| s.fresh(now)) {
        return Ok(s.texts.clone());
    }
    match crate::opgg::fetch_body(URL).await.and_then(|body| parse(&body)) {
        Ok(texts) => {
            log::info!("Item texts with numbers downloaded: {}", texts.len());
            let new = Saved { patch: patch.to_string(), at: now, texts };
            if let Some(Err(e)) = file.as_deref().map(|f| new.write(f)) {
                log::warn!("Could not save the item texts: {}", e);
            }
            Ok(new.texts)
        }
        Err(e) => saved.map(|s| s.texts).ok_or(e),
    }
}

#[cfg(test)]
mod item_text_tests {
    #[test]
    fn keeps_the_texts_and_nothing_else() {
        let body = r#"{"items":[
            {"id":1001,"name":"Boots","price":300,"stats":{"moveSpeed":25},"description":""},
            {"id":3078,"name":"Trinity Force","description":"plain","markup":"<passive>Spellblade</passive>","modes":{"URF":{"markup":"other"}}}
        ]}"#;
        let texts = super::parse(body).unwrap();
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[&3078], "<passive>Spellblade</passive>");
        assert!(super::parse("<html>").is_err());
    }

    #[test]
    fn saved_texts_last_a_day_and_one_patch() {
        use super::{Saved, KEEP_SECS};
        let dir = std::env::temp_dir().join(format!("fogchamp-texts-{}", std::process::id()));
        let file = dir.join("item_texts.json");
        let texts = [(3078i64, "text".to_string())].into_iter().collect();
        Saved { patch: "16.24.1".into(), at: 1_000_000, texts }.write(&file).unwrap();
        let read = Saved::read(&file, "16.24.1").unwrap();
        assert_eq!(read.texts[&3078], "text");
        assert!(read.fresh(1_000_000) && read.fresh(1_000_000 + KEEP_SECS - 1));
        assert!(!read.fresh(1_000_000 + KEEP_SECS) && !read.fresh(999_999));
        assert!(Saved::read(&file, "17.1.1").is_none());
        std::fs::write(&file, "{\"patch\":").unwrap();
        assert!(Saved::read(&file, "16.24.1").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
