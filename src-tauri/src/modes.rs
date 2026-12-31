//! What kind of game a queue or mode is. Riot's code names differ from the
//! names players see: "KIWI" is ARAM: Mayhem (queue 2400, Howling Abyss).
//! src/modes.ts has the names.

const SUMMONERS_RIFT: i64 = 11;

/// Modes without lanes, for the one answer that leaves out the map (the
/// end-of-game block).
const NO_LANES: [&str; 8] = ["ARAM", "KINGPORO", "FIRSTBLOOD", "CHERRY", "STRAWBERRY", "NEXUSBLITZ", "BRAWL", "RUBY"];

/// ARAM and its variants. "KIWI_JADE" is Mayhem with the old champions.
pub fn is_aram(queue_id: i64, mode: &str) -> bool {
    let mode = mode.to_uppercase();
    matches!(queue_id, 65 | 100 | 450 | 720 | 2400) || mode == "ARAM" || mode.starts_with("KIWI")
}

/// Whether players have a lane: only on Summoner's Rift. `map_id` 0 is unknown.
/// The client reports a lane for other modes too, guessed from where they stood.
pub fn has_lanes(queue_id: i64, map_id: i64, mode: &str) -> bool {
    let known = map_id <= 0 || map_id == SUMMONERS_RIFT;
    known && !is_aram(queue_id, mode) && !NO_LANES.contains(&mode.to_uppercase().as_str())
}

/// The same for a game as the client describes it in the match history.
pub fn game_has_lanes(game: &serde_json::Value) -> bool {
    let number = |k: &str| game.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
    has_lanes(number("queueId"), number("mapId"), game.get("gameMode").and_then(|v| v.as_str()).unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mayhem_is_aram() {
        assert!(is_aram(2400, "KIWI") && is_aram(2400, "") && is_aram(0, "KIWI") && is_aram(0, "KIWI_JADE"));
        assert!(is_aram(450, "ARAM") && is_aram(0, "ARAM"));
        assert!(!is_aram(420, "CLASSIC") && !is_aram(480, "SWIFTPLAY") && !is_aram(1700, "CHERRY"));
    }

    #[test]
    fn only_summoners_rift_has_lanes() {
        for (queue, mode) in [(420, "CLASSIC"), (480, "SWIFTPLAY"), (0, "PRACTICETOOL")] {
            assert!(game_has_lanes(&json!({ "queueId": queue, "mapId": 11, "gameMode": mode })), "{mode}");
            assert!(has_lanes(queue, 0, mode), "{mode}");
        }
        assert!(game_has_lanes(&json!({})), "an answer without a mode is left as it is");
        for (queue, map, mode) in [(2400, 12, "KIWI"), (0, 12, "KIWI"), (450, 12, "ARAM"), (1700, 30, "CHERRY"), (2300, 35, "NEW_MODE")] {
            assert!(!game_has_lanes(&json!({ "queueId": queue, "mapId": map, "gameMode": mode })), "{mode}");
        }
        // Without the map, as after a game.
        assert!(!has_lanes(0, 0, "KIWI") && !has_lanes(0, 0, "ARAM") && !has_lanes(0, 0, "CHERRY"));
    }
}
