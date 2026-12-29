//! What each item's passives and actives do, with the numbers. Data Dragon's
//! descriptions leave out every number the game works out ("deals bonus
//! physical damage"); CommunityDragon fills them in from the game's own files.

use std::collections::HashMap;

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

pub async fn fetch() -> Result<HashMap<i64, String>, String> {
    let texts = parse(&crate::opgg::fetch_body(URL).await?)?;
    log::info!("Item texts with numbers: {}", texts.len());
    Ok(texts)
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
}
