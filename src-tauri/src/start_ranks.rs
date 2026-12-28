//! The rank every player had when a game started. The client only knows today's
//! ranks, so after a promotion the player list would show the new one. They are
//! looked up while the game loads and kept here for when it is over, also when
//! it is opened again later. Kept by champion: no names or ids of other players.

use crate::models::{LiveGameState, PostGameStats};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_GAMES: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StartRanks {
    pub game_id: i64,
    /// Champion id to rank ("GOLD III"), or to nothing for an unranked player.
    pub ranks: HashMap<i64, String>,
}

/// The ranks of the live game, if it is the game that just ended.
pub fn from_live(live: &LiveGameState, stats: &PostGameStats) -> Option<StartRanks> {
    if stats.game_id <= 0 { return None; }
    let players = || live.allies.iter().chain(&live.enemies);
    let mut ranks = HashMap::new();
    for p in players().filter(|p| p.champion_id > 0) {
        // On both teams: no telling which one is meant.
        if players().filter(|o| o.champion_id == p.champion_id).count() > 1 { continue; }
        // No wins and no losses with no rank: the lookup may have failed.
        if p.rank.is_empty() && p.ranked_wins + p.ranked_losses == 0 { continue; }
        ranks.insert(p.champion_id, p.rank.clone());
    }
    let same = stats.teams.iter().flat_map(|t| &t.players)
        .all(|p| players().any(|o| o.champion_id == p.champion_id));
    (same && !ranks.is_empty()).then_some(StartRanks { game_id: stats.game_id, ranks })
}

/// Puts them into the player list. Players without one keep today's rank.
pub fn apply(stats: &mut PostGameStats, start: &StartRanks) {
    if stats.game_id != start.game_id { return; }
    for p in stats.teams.iter_mut().flat_map(|t| &mut t.players) {
        if let Some(rank) = start.ranks.get(&p.champion_id) { p.rank = rank.clone(); }
    }
}

/// Adds a game, dropping the oldest above the limit.
fn add(games: &mut Vec<StartRanks>, game: StartRanks) {
    games.retain(|g| g.game_id != game.game_id);
    games.push(game);
    let excess = games.len().saturating_sub(MAX_GAMES);
    games.drain(..excess);
}

pub fn load(app: &tauri::AppHandle) -> Vec<StartRanks> {
    crate::config::data_file(app, "start_ranks.json").ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn remember(app: &tauri::AppHandle, game: StartRanks) {
    let mut games = load(app);
    add(&mut games, game);
    let write = || -> Result<(), String> {
        let text = serde_json::to_string(&games).map_err(|e| e.to_string())?;
        std::fs::write(crate::config::data_file(app, "start_ranks.json")?, text).map_err(|e| e.to_string())
    };
    if let Err(e) = write() { log::warn!("Could not save the ranks at the start: {}", e); }
}

/// For a past game: the ranks it was played at, when known.
pub fn restore(app: &tauri::AppHandle, stats: &mut PostGameStats) {
    if let Some(g) = load(app).iter().find(|g| g.game_id == stats.game_id) { apply(stats, g); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{LiveGamePlayer, PostGamePlayer, PostGameTeam};

    fn live(p: &[(i64, &str)]) -> LiveGameState {
        let of = |(c, r): &(i64, &str)| LiveGamePlayer { champion_id: *c, rank: r.to_string(), ranked_wins: i64::from(!r.is_empty()), ..Default::default() };
        serde_json::from_value(serde_json::json!({
            "queue_name": "", "live_data": null, "recommended_build": null, "recommended_alternatives": null,
            "allies": p[..p.len() / 2].iter().map(of).collect::<Vec<_>>(), "enemies": p[p.len() / 2..].iter().map(of).collect::<Vec<_>>(),
        })).unwrap()
    }
    fn stats(ids: &[i64]) -> PostGameStats {
        let players = ids.iter().map(|&c| PostGamePlayer { champion_id: c, rank: "PLATINUM IV".into(), ..Default::default() }).collect();
        PostGameStats { game_id: 7, teams: vec![PostGameTeam { players, ..Default::default() }], ..Default::default() }
    }
    fn shown(s: &PostGameStats) -> Vec<&str> { s.teams[0].players.iter().map(|p| p.rank.as_str()).collect() }

    #[test]
    fn the_rank_from_before_the_game_is_shown() {
        let mut s = stats(&[1, 2, 3, 4]);
        // 3 could not be looked up and keeps today's rank.
        let r = from_live(&live(&[(1, "GOLD I"), (2, "GOLD II"), (3, ""), (4, "SILVER I")]), &s).unwrap();
        apply(&mut s, &r);
        assert_eq!(shown(&s), ["GOLD I", "GOLD II", "PLATINUM IV", "SILVER I"]);
    }

    #[test]
    fn a_champion_on_both_teams_is_left_alone() {
        let mut s = stats(&[1, 1]);
        assert!(from_live(&live(&[(1, "GOLD I"), (1, "IRON I")]), &s).is_none());
        apply(&mut s, &StartRanks { game_id: 8, ranks: [(1, "IRON I".to_string())].into() });
        assert_eq!(shown(&s), ["PLATINUM IV", "PLATINUM IV"]);
    }

    #[test]
    fn another_game_is_not_mixed_up() {
        assert!(from_live(&live(&[(1, "GOLD I"), (2, "GOLD I")]), &stats(&[1, 5])).is_none());
    }

    #[test]
    fn only_the_newest_games_are_kept() {
        let mut g = vec![];
        for id in 1..=MAX_GAMES as i64 + 5 { add(&mut g, StartRanks { game_id: id, ..Default::default() }); }
        add(&mut g, StartRanks { game_id: 50, ..Default::default() });
        assert_eq!((g.len(), g[0].game_id, g.last().unwrap().game_id), (MAX_GAMES, 6, 50));
    }
}
