mod advisor;
mod build_picks;
mod clip;
mod config;
mod item_texts;
mod launch;
mod lcu;
mod matchups;
mod migrate;
mod mistakes;
mod models;
mod modes;
mod opgg;
mod overlay_place;
mod recorder;
mod start_ranks;
mod tts;
#[cfg(target_os = "windows")]
mod overlay_windows;
#[cfg(target_os = "macos")]
mod overlay_macos;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod tray;

use models::{AppState, ConnectionStatus};
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;

type SharedState = Arc<Mutex<AppState>>;

fn save_config(app: &tauri::AppHandle, s: &models::AppState) {
    // Merge into the on-disk config so other accounts' buckets (and the
    // active one) stay intact even if we don't yet know our puuid.
    let _ = config::update(app, |cfg| {
        cfg.region = s.region.clone();
        cfg.auto_apply = s.auto_apply;
        cfg.tts_enabled = s.tts_enabled;
        cfg.cue_volume = s.cue_volume;
        cfg.gpu_encoder_failed = s.gpu_encoder_failed;
        cfg.video_encoder = s.video_encoder.clone();
        cfg.smaller_files = s.smaller_files;
        cfg.recordings_gb = s.recordings_gb;
        cfg.record_games = s.record_games;
        cfg.match_found_notify = s.match_found_notify;
        cfg.close_to_tray = s.close_to_tray;
        cfg.live_stats = s.live_stats;
        cfg.mini_stats = s.mini_stats.clone();
        cfg.mini_position = s.mini_position.clone();
        cfg.mini_scale = Some(s.mini_scale);
        cfg.mini_spot = s.mini_spot;
        cfg.overlay_position = s.overlay_position.clone();
        cfg.flash_key = s.flash_key.clone();
        cfg.compare_rank = s.compare_rank.clone();
        cfg.overlay_scale = s.overlay_scale;
        cfg.overlay_sized = true;
        cfg.overlay_opacity = s.overlay_opacity;
        if let Some(puuid) = s.summoner_puuid.as_deref() {
            cfg.set_lp_history(puuid, s.lp_history.clone());
            cfg.set_goals(puuid, s.game_goal.clone(), s.goal_history.clone());
            cfg.set_mistakes(puuid, s.mistake_history.clone());
        }
        // If puuid isn't known yet (rare: pre-connect save), don't touch lp buckets.
    });
}

/// Summoner's Rift queues a goal is checked in: ranked solo/flex and the
/// normal queues, the same set the lobby's improvement panel counts. ARAM,
/// customs and the Practice Tool would skew CS/min and vision.
const GOAL_QUEUES: [i64; 5] = [420, 440, 400, 430, 490];

/// What went wrong in a finished game, for the habits on the home screen. None
/// for a remake.
fn game_mistakes(stats: &models::PostGameStats) -> Option<config::GameMistakes> {
    if stats.game_duration_secs < 300 || stats.game_id <= 0 { return None; }
    let me = stats.teams.iter().flat_map(|t| t.players.iter()).find(|p| p.is_local)?;
    Some(config::GameMistakes {
        game_id: stats.game_id,
        timestamp: now_ms(),
        champion_id: me.champion_id,
        mistakes: stats.mistakes.iter().map(|m| config::MistakeMark { kind: m.kind.clone(), time: m.time }).collect(),
    })
}

fn remember_mistakes(history: &mut Vec<config::GameMistakes>, game: config::GameMistakes) {
    if history.iter().any(|g| g.game_id == game.game_id) { return; }
    history.push(game);
    let excess = history.len().saturating_sub(config::MISTAKE_HISTORY_MAX);
    history.drain(..excess);
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64
}

/// Checks the local player's game against the active goal. None when there
/// is no local player or the game was a remake.
fn evaluate_goal(goal: &config::GameGoal, stats: &models::PostGameStats, queue_id: i64, followed: bool) -> Option<config::GoalOutcome> {
    if stats.game_duration_secs < 300 || stats.game_id <= 0 { return None; }
    let me = stats.teams.iter().flat_map(|t| t.players.iter()).find(|p| p.is_local)?;
    let mins = stats.game_duration_secs as f64 / 60.0;
    let round = |v: f64, decimals: i32| { let f = 10f64.powi(decimals); (v * f).round() / f };
    let value = match goal.metric.as_str() {
        "deaths" => me.deaths as f64,
        // From the live trace: only known for a game followed throughout.
        "unspent_gold" if followed => stats.mistakes.iter().filter(|m| m.kind == "unspent_gold").count() as f64,
        "cs_min" => round(me.cs as f64 / mins, 1),
        "vision_min" => round(me.vision_score as f64 / mins, 2),
        "kp" => round(me.kill_participation * 100.0, 0),
        "damage_share" => round(me.damage_share * 100.0, 0),
        _ => return None,
    };
    let met = if matches!(goal.metric.as_str(), "deaths" | "unspent_gold") { value <= goal.target } else { value >= goal.target };
    Some(config::GoalOutcome {
        game_id: stats.game_id,
        timestamp: now_ms(),
        metric: goal.metric.clone(),
        target: goal.target,
        value,
        met,
        champion_id: me.champion_id,
        queue_id,
    })
}

const FLASH_SPELL_ID: i64 = 4;

/// Which key the player habitually puts Flash on, from recent match history.
/// Needs a few games and a clear majority; otherwise we leave OP.GG's order.
fn detect_flash_key(history: &[models::MatchHistoryEntry]) -> Option<String> {
    let (mut on_d, mut on_f) = (0, 0);
    for e in history.iter().take(20) {
        if e.spell_ids[0] == FLASH_SPELL_ID { on_d += 1; }
        if e.spell_ids[1] == FLASH_SPELL_ID { on_f += 1; }
    }
    if on_d + on_f < 3 { return None; }
    if on_d * 3 >= (on_d + on_f) * 2 { Some("D".into()) }
    else if on_f * 3 >= (on_d + on_f) * 2 { Some("F".into()) }
    else { None }
}

/// Adds a reading of the rank when it differs from the last one. Returns whether
/// it did.
fn record_lp(history: &mut Vec<config::LpEntry>, ranked: &models::RankedInfo, game_id: Option<i64>) -> bool {
    if matches!(ranked.tier.as_str(), "" | "NONE" | "UNRANKED")
        || history.last().is_some_and(|l| l.lp == ranked.lp && l.tier == ranked.tier && l.rank == ranked.rank)
    {
        return false;
    }
    history.push(config::LpEntry {
        timestamp: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64,
        lp: ranked.lp,
        tier: ranked.tier.clone(),
        rank: ranked.rank.clone(),
        game_id,
    });
    let excess = history.len().saturating_sub(LP_HISTORY_MAX);
    history.drain(..excess);
    true
}

fn remember_player(app: &tauri::AppHandle, s: &AppState) {
    let Some(puuid) = s.summoner_puuid.clone() else { return };
    if s.match_history.is_empty() { return; }
    config::save_last_player(app, &config::LastPlayer {
        puuid, name: s.summoner_name.clone(), ranked: s.ranked.clone(), match_history: s.match_history.clone(),
    });
}

/// Shows the last player's own games until the client is there.
fn restore_player(s: &mut AppState, cfg: &config::UserConfig, last: config::LastPlayer) {
    s.lp_history = cfg.lp_history_for(&last.puuid);
    (s.game_goal, s.goal_history) = cfg.goals_for(&last.puuid);
    s.mistake_history = cfg.mistakes_for(&last.puuid);
    s.summoner_puuid = Some(last.puuid);
    s.summoner_name = last.name;
    s.ranked = last.ranked;
    set_match_history(s, last.match_history);
}

fn set_match_history(s: &mut AppState, history: Vec<models::MatchHistoryEntry>) {
    s.flash_key_detected = detect_flash_key(&history);
    s.match_history = history;
    orient_build_spells(s);
}

/// The client's screens after a game: the wait for the numbers (often under a
/// second), honor, and the stats. Leaving from the honor screen skips the last
/// one, and the game was then neither shown nor linked to its recording.
fn after_game(phase: &str) -> bool {
    matches!(phase, "WaitingForStats" | "PreEndOfGame" | "EndOfGame")
}

/// Whether the client is in the game we have been following.
fn same_game(live: &models::LiveGameState, game_id: i64) -> bool {
    game_id > 0 && live.game_id == game_id && !live.allies.is_empty()
}

/// Champion select is over.
fn forget_draft(s: &mut AppState) {
    s.champion_id = None;
    s.build = None;
    s.build_alternatives = None;
    s.team_items = None;
    s.suggested_build = None;
    s.build_picks = Default::default();
    s.matchup = None;
    s.counters.clear();
    s.draft = None;
    s.advice = None;
}

/// Whether the summary of the game that just ended is still to come. `waiting`:
/// its live data has not been used yet. That counts also while an older match
/// is open or after Back from one, or the game would never be taken in.
fn summary_due(status: &ConnectionStatus, dismissed: bool, waiting: bool) -> bool {
    waiting || (*status != ConnectionStatus::PostGame && !dismissed)
}

/// The client usually has its stats within seconds of the end of a game, but
/// has been seen to answer 404 for as long as its post-game screen was open.
/// After this long the game is read from match history instead.
const DETAILS_AFTER: std::time::Duration = std::time::Duration::from_secs(10);
const DETAILS_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
/// Some games are never there (TFT).
const DETAILS_TRIES: u32 = 30;
/// A recording does not wait longer than this for the result of its game.
const RECORDING_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The wait for the stats of one finished game.
struct StatsWait {
    since: std::time::Instant,
    failures: u32,
    details_tries: u32,
    details_at: Option<std::time::Instant>,
}

impl StatsWait {
    fn new() -> Self {
        StatsWait { since: std::time::Instant::now(), failures: 0, details_tries: 0, details_at: None }
    }

    /// Whether to look in match history at `now`.
    fn details_due(&self, now: std::time::Instant) -> bool {
        now.duration_since(self.since) >= DETAILS_AFTER
            && self.details_tries < DETAILS_TRIES
            && self.details_at.is_none_or(|t| now.duration_since(t) >= DETAILS_EVERY)
    }

    /// The stats of the game that just ended: the client's own, else those in
    /// match history once the client has had its time.
    async fn stats(&mut self, creds: &models::LcuCredentials, live_game_id: i64) -> Option<models::PostGameStats> {
        match lcu::get_end_of_game_stats(creds).await {
            Ok(stats) => return Some(stats),
            Err(e) => {
                // Asked every second: not a line for each.
                if self.failures % 30 == 0 {
                    log::warn!("Failed to fetch post-game stats: {}", e);
                }
                self.failures += 1;
            }
        }
        let now = std::time::Instant::now();
        if !self.details_due(now) {
            return None;
        }
        self.details_at = Some(now);
        self.details_tries += 1;
        let id = if live_game_id > 0 { live_game_id } else { lcu::get_current_game_id(creds).await? };
        match lcu::get_match_details(creds, id).await {
            Ok(stats) if stats.game_id == id && stats.teams.iter().any(|t| !t.players.is_empty()) => {
                log::info!("Post-game stats taken from match history: game {id}, try {}", self.details_tries);
                Some(stats)
            }
            Ok(_) => None,
            Err(e) => {
                if self.details_tries == 1 || self.details_tries == DETAILS_TRIES {
                    log::info!("Game {id} is not in match history (try {}): {e}", self.details_tries);
                }
                None
            }
        }
    }
}

/// How long to wait before asking for match history again after a game: a
/// minute of short waits, then five of longer ones. Some games are never there
/// (Practice Tool, TFT).
fn history_delay(tries: u32) -> Option<std::time::Duration> {
    match tries {
        0..20 => Some(std::time::Duration::from_secs(3)),
        20..40 => Some(std::time::Duration::from_secs(15)),
        _ => None,
    }
}

fn in_history(history: &[models::MatchHistoryEntry], game_id: i64) -> bool {
    history.iter().any(|m| m.game_id == game_id)
}

/// Takes in a list that has the finished game, unless another account has
/// logged in since it was asked for.
fn take_history(s: &mut AppState, asked_by: &Option<String>, game_id: i64, history: Vec<models::MatchHistoryEntry>) -> bool {
    if s.summoner_puuid != *asked_by || !in_history(&history, game_id) {
        return false;
    }
    set_match_history(s, history);
    true
}

/// Puts a finished game in the recent games as soon as the client lists it. On
/// its own, since the player can be anywhere by then: on the client's
/// post-game screen with Home open here, in an older match, in the next lobby.
fn add_to_history(game_id: i64, creds: &models::LcuCredentials, state: &SharedState, app: &tauri::AppHandle) {
    if game_id <= 0 {
        return;
    }
    let (creds, state, app) = (creds.clone(), Arc::clone(state), app.clone());
    tauri::async_runtime::spawn(async move {
        let asked_by = state.lock().await.summoner_puuid.clone();
        let mut tries = 0;
        while let Some(delay) = history_delay(tries) {
            tries += 1;
            {
                let s = state.lock().await;
                if s.summoner_puuid != asked_by || in_history(&s.match_history, game_id) {
                    return;
                }
            }
            if let Ok(history) = lcu::get_match_history(&creds).await {
                let mut s = state.lock().await;
                if take_history(&mut s, &asked_by, game_id, history) {
                    relink_recordings(&app, &s.match_history);
                    fill_recording_gold(&app, &creds);
                    remember_player(&app, &s);
                    let _ = app.emit("app-state-changed", s.clone());
                    log::info!("Game {game_id} added to recent games (try {tries})");
                    return;
                }
            }
            tokio::time::sleep(delay).await;
        }
        log::info!("Game {game_id} did not come in match history");
    });
}

/// Links recordings without a game to theirs once match history is in
/// (recorder::relink), off the poll loop.
fn relink_recordings(app: &tauri::AppHandle, history: &[models::MatchHistoryEntry]) {
    let (app, history) = (app.clone(), history.to_vec());
    std::thread::spawn(move || {
        let dir = recorder::recordings_dir(&app);
        if recorder::relink(&dir, &history) > 0 {
            let _ = app.emit("recordings-changed", ());
        }
    });
}

/// Gives recordings the match's own gold curve. Theirs was measured live,
/// when only the value of everyone's items is known; the real one exists a
/// little after the game. Covers older recordings too.
fn fill_recording_gold(app: &tauri::AppHandle, creds: &models::LcuCredentials) {
    static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let (app, creds) = (app.clone(), creds.clone());
    tauri::async_runtime::spawn(async move {
        let dir = recorder::recordings_dir(&app);
        // A recording that is being saved right now gets its file in a moment.
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        let mut done = 0;
        for id in recorder::games_without_real_gold(&dir) {
            match lcu::get_gold_timeline_for_game(&creds, id).await {
                Ok(t) => done += recorder::set_real_gold(&dir, id, &t.gold) as i32,
                Err(e) => log::info!("recording: no gold timeline for {id} yet: {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
        if done > 0 {
            log::info!("recording: real gold curve in {done} recording(s)");
            let _ = app.emit("recordings-changed", ());
        }
        RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// Swaps the build's spells (and the spell alternatives) so Flash sits on
/// the user's key. Done when the build is stored, so the UI shows the same
/// order the client receives and every apply path inherits it.
/// The suggested build with the player's choices in it, Flash on their key.
fn combine_build(s: &mut AppState) {
    s.build = s.suggested_build.as_ref().map(|b| s.build_picks.on(b));
    orient_build_spells(s);
}

/// One write to the client at a time: two rune pages made at once would delete
/// each other's.
static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The build as it is once it is our turn to write: the player may have chosen
/// something else while we waited.
async fn current_build(state: &SharedState, champion_id: i64) -> Option<models::ChampionBuild> {
    let s = state.lock().await;
    if s.champion_id == Some(champion_id) { s.build.clone() } else { None }
}

fn orient_build_spells(s: &mut AppState) {
    let key = match s.flash_key.as_str() {
        "D" | "F" => Some(s.flash_key.clone()),
        "auto" => s.flash_key_detected.clone(),
        _ => None,
    };
    let Some(key) = key else { return };
    let flash_slot = if key == "D" { 0 } else { 1 };
    let orient = |ids: &mut [i64; 2]| {
        if ids[1 - flash_slot] == FLASH_SPELL_ID && ids[flash_slot] != FLASH_SPELL_ID {
            ids.swap(0, 1);
        }
    };
    if let Some(ids) = s.build.as_mut().and_then(|b| b.summoner_spells.as_mut()) {
        orient(ids);
    }
    if let Some(ids) = s.suggested_build.as_mut().and_then(|b| b.summoner_spells.as_mut()) {
        orient(ids);
    }
    if let Some(ids) = s.build_picks.spells.as_mut() {
        orient(ids);
    }
    if let Some(alts) = s.build_alternatives.as_mut() {
        for opt in alts.summoner_spells.iter_mut() {
            orient(&mut opt.ids);
        }
    }
}

fn notify(app: &tauri::AppHandle, title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        let _ = std::process::Command::new("osascript")
            .arg("-e")
            .arg(format!(
                "display notification \"{}\" with title \"{}\" sound name \"Glass\"",
                body.replace('"', "\\\""),
                title.replace('"', "\\\"")
            ))
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use tauri_plugin_notification::NotificationExt;
        if let Err(e) = app.notification().builder().title(title).body(body).show() {
            log::warn!("Notification failed: {}", e);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, title, body);
    }
}

/// Whether the main window is on screen: not minimised and not in the tray.
/// If that cannot be told, it counts as on screen.
fn main_window_open(app: &tauri::AppHandle) -> bool {
    app.get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false))
}

/// Sends the running game's numbers to the windows: always to the overlay
/// (its voice cues run while it is hidden), to the main window only when it is
/// open. Once open again it is up to date with the next poll.
fn emit_live(app: &tauri::AppHandle, live: &models::LiveGameState, main_open: bool) {
    let _ = app.emit_filter("live-changed", models::LiveTick::from(live), |target| {
        matches!(target, tauri::EventTarget::WebviewWindow { label } if label == "overlay" || (main_open && label == "main"))
    });
}

/// Whether the FogChamp main window has keyboard focus. A notification is
/// pointless when the user is already looking at the app.
fn main_window_focused(app: &tauri::AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false)
}

fn map_position(pos: &str) -> &'static str {
    match pos {
        "top" => "top",
        "jungle" => "jungle",
        "middle" | "mid" => "mid",
        "bottom" | "adc" => "adc",
        "utility" | "support" => "support",
        _ => "mid",
    }
}

/// What a recording is of: queue, champion and key moments from the live
/// game, and the result from post-game stats when the game reached them
/// (the Practice Tool and remakes never do).
fn recording_info(s: &AppState, post: Option<&models::PostGameStats>) -> recorder::GameInfo {
    let mut info = recorder::GameInfo::default();
    let me = |n: &str| {
        let key = |x: &str| x.split('#').next().unwrap_or(x).trim().to_lowercase();
        key(n) == key(s.summoner_name.as_deref().unwrap_or(""))
    };
    if let Some(lg) = &s.live_game {
        info.queue = lg.queue_name.clone();
        if let Some(p) = lg.allies.iter().find(|p| me(&p.summoner_name)) {
            info.champion_id = p.champion_id;
            if let Some(l) = &p.live {
                (info.kills, info.deaths, info.assists) = (l.kills, l.deaths, l.assists);
            }
        }
        if let Some(ld) = &lg.live_data {
            info.moments = ld.moments.clone();
            info.win = ld.moments.iter().find(|m| m.kind == "end").map(|m| m.ally);
        }
        info.mistakes = detect_mistakes(s);
    }
    if let Some(stats) = post {
        info.game_id = stats.game_id;
        info.gold_timeline = stats.gold_timeline.clone();
        info.mistakes = stats.mistakes.clone();
        for team in &stats.teams {
            if let Some(p) = team.players.iter().find(|p| p.is_local) {
                info.win = Some(team.is_winner);
                info.champion_id = p.champion_id;
                (info.kills, info.deaths, info.assists) = (p.kills, p.deaths, p.assists);
            }
        }
    }
    info
}

/// The same for a game whose stats never came. It gets its game id only with a
/// known result: without one, `recorder::relink` fills in both later.
fn recording_info_without_stats(s: &AppState) -> recorder::GameInfo {
    let mut info = recording_info(s, None);
    if info.win.is_some() {
        info.game_id = s.live_game.as_ref().map_or(0, |g| g.game_id);
    }
    info
}

/// The local player's mistakes from the live game's trace and its death
/// events. Computed here, in Rust, when the game ends: the trace never leaves
/// the backend, and the result is stored in both `PostGameStats` and the
/// recording's metadata, so the library can show it long after the game.
fn detect_mistakes(s: &AppState) -> Vec<models::Mistake> {
    let Some(lg) = &s.live_game else { return vec![] };
    let Some(ld) = &lg.live_data else { return vec![] };
    let key = |x: &str| x.split('#').next().unwrap_or(x).trim().to_lowercase();
    let me = key(s.summoner_name.as_deref().unwrap_or(""));
    let position = lg.allies.iter()
        .find(|p| key(&p.summoner_name) == me)
        .map(|p| p.position.as_str())
        .unwrap_or("");
    let deaths: Vec<f64> = ld.moments.iter().filter(|m| m.kind == "death").map(|m| m.time).collect();
    mistakes::detect(&ld.trace, &deaths, position, &ld.game_mode)
}

/// Mirrors the recorder's status and the permission into AppState, emitting
/// only on change. Called every poll.
async fn sync_recording_status(state: &SharedState, rec: &recorder::SharedRecorder, app: &tauri::AppHandle) {
    let mut s = state.lock().await;
    if !s.record_games {
        return;
    }
    let status = recorder::status(rec);
    let permission = recorder::has_permission();
    if s.recording != status || s.recording_permission != permission {
        s.recording = status;
        s.recording_permission = permission;
        let _ = app.emit("app-state-changed", s.clone());
    }
}

/// Asks macOS for Screen Recording, once per run. The earlier answer is dropped
/// first: one given to an older build looks on in System Settings but does
/// nothing. Only once, or it would drop the one the player has just given, which
/// counts only after a restart.
async fn ask_screen_recording() {
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if recorder::has_permission() || ASKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let reset = tokio::process::Command::new("tccutil").args(["reset", "ScreenCapture", DATA_FOLDER]).output().await;
        log::info!("Screen Recording reset: {:?}", reset.map(|o| o.status));
    }
    recorder::request_permission(); // puts the app on the list
}

/// The button for Screen Recording: asks, and opens the list to turn it on in.
#[tauri::command]
async fn allow_screen_recording(state: tauri::State<'_, SharedState>, app_handle: tauri::AppHandle) -> Result<(), String> {
    if !recorder::has_permission() {
        ask_screen_recording().await;
        let mut s = state.lock().await;
        s.recording_asked = true;
        let _ = app_handle.emit("app-state-changed", s.clone());
    }
    open_access_settings("screen".to_string(), app_handle).await
}

/// Opens a page of macOS' System Settings.
#[tauri::command]
async fn open_access_settings(page: String, app_handle: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = match page.as_str() {
        "keys" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        "screen" => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        "downloads" => "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
        "notifications" => "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
        _ => return Err(format!("Unknown page: {page}")),
    };
    app_handle.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Whether clips can be saved. macOS asks at the first try, and this waits for
/// the answer.
#[tauri::command]
async fn check_downloads(app_handle: tauri::AppHandle) -> Result<bool, String> {
    let dir = clips_dir(&app_handle)?;
    tokio::task::spawn_blocking(move || match std::fs::read_dir(&dir) {
        Ok(_) => true,
        Err(e) => {
            log::warn!("Downloads folder: {e}");
            false
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_notification(app_handle: tauri::AppHandle) -> Result<(), String> {
    notify(&app_handle, "Match found", "This is only a test.");
    Ok(())
}

/// Starts the app again, for a permission that counts only then.
#[tauri::command]
async fn restart_app(state: tauri::State<'_, SharedState>, app_handle: tauri::AppHandle) -> Result<(), String> {
    {
        let s = state.lock().await;
        if s.status == ConnectionStatus::InGame || s.recording.active {
            return Err("Restart after the game: it would cut the recording short.".to_string());
        }
    }
    log::info!("Restart asked for");
    #[cfg(target_os = "macos")]
    {
        // Through `open`, as from the Dock, once this one is gone. Started
        // directly it would not be an app of its own to macOS.
        let bundle = std::env::current_exe().ok()
            .and_then(|exe| exe.ancestors().find(|p| p.extension().is_some_and(|x| x == "app")).map(|p| p.to_path_buf()));
        if let Some(bundle) = bundle {
            std::process::Command::new("sh")
                .args(["-c", "n=0; while kill -0 \"$1\" 2>/dev/null && [ $n -lt 50 ]; do sleep 0.2; n=$((n+1)); done; open \"$2\"", "sh"])
                .arg(std::process::id().to_string())
                .arg(bundle)
                .spawn()
                .map_err(|e| e.to_string())?;
            app_handle.exit(0);
            return Ok(());
        }
    }
    app_handle.restart()
}

/// Finalises the recording off the async runtime and tells the UI.
fn finish_recording(rec: &recorder::SharedRecorder, app: &tauri::AppHandle, info: recorder::GameInfo) {
    let (rec, app) = (rec.clone(), app.clone());
    tokio::task::spawn_blocking(move || {
        let saved = recorder::finish(&rec, info);
        let state = app.state::<SharedState>().inner().clone();
        tauri::async_runtime::block_on(sync_recording_status(&state, &rec, &app));
        if let Some((result, closed)) = saved {
            if closed {
                recorder::make_plain(&result.path);
            }
            let _ = app.emit("recordings-changed", ());
        }
    });
}

/// Ends the recording of a game that is over while the client is closed: then
/// no poll loop is there to do it. The client can also restart during a game, so
/// the game itself is asked, and has to stay silent `GAME_GONE` times in a row.
async fn close_recording_without_client(silent: &mut u32, state: &SharedState, app: &tauri::AppHandle) {
    const GAME_GONE: u32 = 3;
    let rec = app.state::<recorder::SharedRecorder>().inner().clone();
    if !recorder::is_recording(&rec) || lcu::fetch_live_data().await.is_ok() {
        *silent = 0;
        return;
    }
    *silent += 1;
    if *silent >= GAME_GONE {
        *silent = 0;
        log::info!("recording: the client is closed and the game is over");
        let info = recording_info_without_stats(&*state.lock().await);
        finish_recording(&rec, app, info);
        recorder::reset_game(&rec);
    }
}

#[tauri::command]
async fn set_record_games(
    enabled: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if enabled && recorder::SUPPORTED && !recorder::has_permission() {
        // Ask now rather than as the next game loads.
        ask_screen_recording().await;
    }
    let mut s = state.lock().await;
    s.record_games = enabled;
    s.recording_permission = recorder::has_permission();
    s.recording_asked |= enabled && !s.recording_permission;
    if !enabled {
        s.recording.error = None;
    }
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

#[tauri::command]
async fn list_recordings(app_handle: tauri::AppHandle) -> Result<Vec<recorder::RecordingEntry>, String> {
    let dir = recorder::recordings_dir(&app_handle);
    tokio::task::spawn_blocking(move || recorder::list(&dir)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_recording_kept(id: String, kept: bool, app_handle: tauri::AppHandle) -> Result<(), String> {
    recorder::set_kept(&recorder::recordings_dir(&app_handle), &id, kept)?;
    let _ = app_handle.emit("recordings-changed", ());
    Ok(())
}

#[tauri::command]
async fn delete_recording(id: String, app_handle: tauri::AppHandle) -> Result<(), String> {
    recorder::delete(&recorder::recordings_dir(&app_handle), &id)?;
    let _ = app_handle.emit("recordings-changed", ());
    Ok(())
}

/// Full item prices, which the UI has from Data Dragon.
#[tauri::command]
fn set_item_prices(prices: std::collections::HashMap<i64, f64>) {
    lcu::set_item_prices(prices);
}

/// Item texts with their numbers, for the tooltips.
#[tauri::command]
async fn get_item_texts(patch: String) -> Result<std::collections::HashMap<i64, String>, String> {
    item_texts::get(data_dir().map(|d| d.join("item_texts.json")), &patch).await
}

/// An error in the page, which has no log of its own.
#[tauri::command]
fn log_ui_error(window: tauri::WebviewWindow, message: String) {
    let text: String = message.chars().map(|c| if c.is_control() { ' ' } else { c }).take(1500).collect();
    log::error!("the {} window: {text}", window.label());
}

/// How opening a recording went, for the log.
#[tauri::command]
fn log_playback(id: String, note: String) {
    let clean = |s: String| s.chars().filter(|c| !c.is_control()).take(300).collect::<String>();
    log::info!("playback of {}: {}", clean(id), clean(note));
}

#[tauri::command]
async fn open_recordings_folder(app_handle: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = recorder::recordings_dir(&app_handle);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app_handle.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// Where exported clips go: Downloads, because that is where the share
/// sheets of Discord and browsers open first. Not the recordings folder:
/// everything there is listed as a recording and pruned after ten games.
fn clips_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().download_dir().map_err(|_| "Couldn't find your Downloads folder".to_string())
}

/// Copies [start, end) of a recording (video seconds) into a new MP4 in
/// Downloads, without re-encoding. `title` names the file ("Ahri 12m05s").
#[tauri::command]
async fn export_clip(
    id: String,
    start: f64,
    end: f64,
    title: Option<String>,
    app_handle: tauri::AppHandle,
) -> Result<clip::ClipResult, String> {
    let src = recorder::video_for(&recorder::recordings_dir(&app_handle), &id)?;
    let dir = clips_dir(&app_handle)?;
    let name: String = title
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '\'' | '.'))
        .take(60)
        .collect();
    let name = name.trim().trim_start_matches('.');
    let stem = if name.is_empty() { "FogChamp clip".to_string() } else { format!("FogChamp {name}") };
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let started = std::time::Instant::now();
        let r = clip::export(&src, &clip::unique_path(&dir, &stem), start, end);
        match &r {
            Ok(c) => log::info!("clip exported in {:.2}s: {c:?}", started.elapsed().as_secs_f64()),
            Err(e) => log::warn!("clip export failed: {e}"),
        }
        r.map_err(|e| format!("Couldn't export the clip: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Shows an exported clip selected in Finder / Explorer.
#[tauri::command]
async fn reveal_clip(path: String, app_handle: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let path = std::path::PathBuf::from(path);
    let inside = path.parent().is_some_and(|p| clips_dir(&app_handle).is_ok_and(|d| d == p));
    if !inside || path.extension().is_none_or(|x| x != "mp4") {
        return Err("Not an exported clip".into());
    }
    app_handle.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_state(state: tauri::State<'_, SharedState>) -> Result<AppState, String> {
    Ok(state.lock().await.clone())
}

#[tauri::command]
async fn set_auto_apply(
    enabled: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.auto_apply = enabled;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

#[tauri::command]
async fn set_region(
    region: String,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.region = region;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// Watches for the LoL client to start, connects, runs the poll loop,
/// and reconnects automatically when the client restarts.
async fn watcher_loop(state: SharedState, app_handle: tauri::AppHandle) {
    loop {
        // Phase 1: Wait for LCU to become available
        let mut silent = 0;
        let creds = loop {
            if let Some(creds) = lcu::read_lockfile() {
                if let Ok(summoner) = lcu::get_current_summoner(&creds).await {
                    let (history, ranked) = tokio::join!(lcu::get_match_history(&creds), lcu::get_ranked_stats(&creds));
                    let mut s = state.lock().await;
                    s.status = ConnectionStatus::Connected;
                    s.summoner_name = summoner.game_name;
                    s.summoner_id = summoner.summoner_id;
                    let new_puuid = summoner.puuid.filter(|p| !p.is_empty());
                    // Hydrate lp_history from the right bucket on first
                    // connect or genuine account switch. We only treat
                    // Some(other) as a switch — None means the LCU didn't
                    // return puuid this poll, not that the account changed.
                    if let Some(ref puuid) = new_puuid {
                        let switched = s.summoner_puuid.as_ref() != Some(puuid);
                        s.summoner_puuid = Some(puuid.clone());
                        if switched {
                            // Not another account's games.
                            s.match_history.clear();
                            s.ranked = None;
                            let cfg = config::load(&app_handle);
                            let history = cfg.lp_history_for(puuid);
                            s.lp_history = history;
                            let (goal, goal_history) = cfg.goals_for(puuid);
                            s.game_goal = goal;
                            s.goal_history = goal_history;
                            s.mistake_history = cfg.mistakes_for(puuid);
                            // Persist the migration so the next account
                            // that logs in doesn't inherit the legacy bucket.
                            if !cfg.legacy_lp_history.is_empty() && !cfg.accounts.contains_key(puuid) {
                                save_config(&app_handle, &s);
                            }
                        }
                    }
                    // Match history and ranked stats
                    if let Ok(history) = history {
                        relink_recordings(&app_handle, &history);
                        fill_recording_gold(&app_handle, &creds);
                        set_match_history(&mut s, history);
                    }
                    if let Ok(ranked) = ranked {
                        record_lp(&mut s.lp_history, &ranked, None);
                        s.ranked = Some(ranked);
                    }
                    remember_player(&app_handle, &s);
                    let _ = app_handle.emit("app-state-changed", s.clone());
                    log::info!("Connected to LCU");
                    break creds;
                }
            }
            close_recording_without_client(&mut silent, &state, &app_handle).await;
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        };

        // Phase 2: Run poll loop (returns when LCU disconnects)
        poll_loop(creds, Arc::clone(&state), app_handle.clone()).await;

        // Phase 3: LCU disconnected, loop back to watch
        log::info!("LCU disconnected, watching for reconnect...");
    }
}

/// The general OP.GG build for the champion in hand, kept so the matchup
/// adjustment is always re-derived from it rather than stacked on a previous one.
struct BaseBuild {
    champion_id: i64,
    position: String,
    build: models::ChampionBuild,
    profile: models::BuildProfile,
    counter_games: std::collections::HashMap<i64, i64>,
}

/// Adjusts the build to the lane opponent once one can be identified, and
/// again whenever it changes. Re-applies to the client if auto-apply is on.
async fn refresh_matchup(
    creds: &models::LcuCredentials,
    state: &SharedState,
    app_handle: &tauri::AppHandle,
    base: &BaseBuild,
    draft: &models::DraftState,
    matchup_key: &mut Option<(i64, i64)>,
) {
    if !opgg::matchup_adjusts_position(&base.position) {
        return;
    }
    let enemies: Vec<(i64, String)> = draft.enemies.iter()
        .filter(|e| e.champion_id > 0)
        .map(|e| (e.champion_id, e.position.clone()))
        .collect();
    let Some(opponent) = opgg::pick_lane_opponent(&base.position, &enemies, &base.counter_games) else { return };
    if *matchup_key == Some((base.champion_id, opponent)) {
        return;
    }
    // Set before fetching so a failed request is not retried every second.
    *matchup_key = Some((base.champion_id, opponent));

    let games = base.counter_games.get(&opponent).copied().unwrap_or(0);
    let (build, matchup) = if games >= opgg::MATCHUP_MIN_GAMES {
        let region = state.lock().await.region.clone();
        match opgg::fetch_matchup_data(&region, base.champion_id, &base.position, opponent).await {
            Ok(data) => {
                let (build, changes) = opgg::adjust_for_matchup(&base.build, &base.profile, &data);
                log::info!("Matchup vs {}: {} significant shifts", opponent, changes.len());
                (build, Some(models::MatchupAdjustment { opponent_id: opponent, games, changes }))
            }
            Err(e) => {
                log::warn!("Failed to fetch matchup build: {}", e);
                return;
            }
        }
    } else {
        // Too few games to trust; undo any adjustment made for a previous opponent.
        (base.build.clone(), None)
    };

    let (old, build, auto_apply, summoner_id, alts, adjusted_vs, team) = {
        let mut s = state.lock().await;
        if s.champion_id != Some(base.champion_id) {
            return;
        }
        let old = s.build.clone();
        s.suggested_build = Some(build);
        let adjusted_vs = matchup.as_ref().map(|m| m.opponent_id);
        s.matchup = matchup;
        // What the player chose stays.
        combine_build(&mut s);
        let Some(build) = s.build.clone() else { return };
        let _ = app_handle.emit("app-state-changed", s.clone());
        (old, build, s.auto_apply, s.summoner_id, s.build_alternatives.clone(), adjusted_vs, s.team_items.clone())
    };

    if !auto_apply {
        return;
    }
    let _writing = WRITING.lock().await;
    let build = current_build(state, base.champion_id).await.unwrap_or(build);
    let runes_changed = old.as_ref().and_then(|b| b.runes.as_ref()).map(|r| &r.selected_perk_ids)
        != build.runes.as_ref().map(|r| &r.selected_perk_ids);
    let items_changed = old.as_ref().map(|b| (&b.starter_items, &b.boots, &b.core_items))
        != Some((&build.starter_items, &build.boots, &build.core_items));
    if runes_changed {
        if let Some(ref runes) = build.runes {
            let name = rune_page_name(creds, Some(base.champion_id), adjusted_vs).await;
            if let Err(e) = lcu::apply_runes(creds, runes, &name).await {
                log::warn!("Failed to apply matchup runes: {}", e);
            }
        }
    }
    if items_changed {
        if let Some(sid) = summoner_id {
            if let Err(e) = lcu::apply_item_set(creds, sid, base.champion_id, &build, alts.as_ref(), team.as_ref()).await {
                log::warn!("Failed to apply matchup items: {}", e);
            }
        }
    }
}

/// "Fog: Ahri", or "Fog: Ahri vs Sylas" when the runes were adjusted to the
/// lane opponent. Names come from the client's game data.
async fn rune_page_name(creds: &models::LcuCredentials, champion_id: Option<i64>, adjusted_vs: Option<i64>) -> String {
    let champion = match champion_id {
        Some(id) => lcu::champion_name(creds, id).await,
        None => None,
    };
    let opponent = match adjusted_vs {
        Some(id) => lcu::champion_name(creds, id).await,
        None => None,
    };
    lcu::rune_page_title(champion.as_deref(), opponent.as_deref())
}

/// Gathers what the pick advisor needs: matchups, mastery and recent games.
async fn pick_advice(
    state: &SharedState,
    draft: &models::DraftState,
    region: &str,
    position: &str,
    lane: &[advisor::LaneChampion],
    mastery: &std::collections::HashMap<i64, advisor::Mastery>,
    pickable: &std::collections::HashSet<i64>,
) -> advisor::PickAdvice {
    let picked = |p: &&models::DraftPlayer| p.champion_id > 0;
    let me = draft.allies.iter().find(|a| a.is_local);
    let allies: Vec<i64> = draft.allies.iter().filter(|a| !a.is_local).filter(picked).map(|a| a.champion_id).collect();
    let taken: std::collections::HashSet<i64> = allies.iter().copied()
        .chain(draft.enemies.iter().filter(picked).map(|e| e.champion_id))
        .chain(draft.ally_bans.iter().chain(&draft.enemy_bans).copied())
        .collect();
    let opponent = draft.enemies.iter().filter(picked)
        .find(|e| !e.position.is_empty() && map_position(&e.position) == position);

    let facing: Vec<i64> = match opponent {
        Some(e) => vec![e.champion_id],
        None => advisor::likely_opponents(lane, &taken).iter().map(|o| o.champion_id).collect(),
    };
    let requests: Vec<_> = facing.into_iter().map(|id| {
        let (region, position) = (region.to_string(), position.to_string());
        (id, tokio::spawn(async move { opgg::fetch_matchups(&region, id, &position).await }))
    }).collect();
    let mut matchups = std::collections::HashMap::new();
    for (id, request) in requests {
        match request.await {
            Ok(Ok(m)) => { matchups.insert(id, m); }
            Ok(Err(e)) => log::warn!("No matchups for {}: {}", id, e),
            Err(e) => log::warn!("Matchup request for {} died: {}", id, e),
        }
    }

    let mut recent = std::collections::HashMap::new();
    for m in &state.lock().await.match_history { *recent.entry(m.champion_id).or_insert(0) += 1; }

    advisor::advise(&advisor::Draft {
        position,
        lane,
        opponent: opponent.map(|e| e.champion_id),
        matchups: &matchups,
        allies: &allies,
        taken: &taken,
        pickable,
        hovered: me.map(|m| m.champion_id).filter(|id| *id > 0 && !taken.contains(id)),
        mastery,
        recent: &recent,
    })
}

/// The player's champion and OP.GG lane in the running game, to look its
/// build up when the app was opened after champion select.
fn my_pick(s: &models::AppState) -> Option<(i64, &'static str)> {
    let game = s.live_game.as_ref()?;
    let mode = game.live_data.as_ref()?.game_mode.as_str();
    let me = game.allies.iter().find(|p| p.is_local && p.champion_id > 0)?;
    let lane = match mode {
        m if modes::is_aram(game.queue_id, m) => "aram",
        "CLASSIC" | "PRACTICETOOL" | "SWIFTPLAY" => match me.position.to_lowercase().as_str() {
            "" | "none" => advisor::main_lane(&s.match_history).unwrap_or("mid"),
            p => map_position(p),
        },
        _ => return None,
    };
    Some((me.champion_id, lane))
}

/// Wait before a failed build fetch is repeated: 3 s, doubling up to 30 s, so
/// an OP.GG outage is not met with a request on every poll.
fn build_retry_delay(failures: u32) -> std::time::Duration {
    std::time::Duration::from_secs((3u64 << failures.min(4)).min(30))
}

struct LaneData {
    region: String,
    position: &'static str,
    champions: Vec<advisor::LaneChampion>,
}

/// Several months of ranked games, for the periods of the LP graph.
const LP_HISTORY_MAX: usize = 1000;
const RANKED_SOLO: i64 = 420;
/// How many times, once a second, the post-game screen asks for the new LP.
const LP_TRIES: u32 = 60;

/// How often a running game sends the whole state rather than a `LiveTick`.
const FULL_STATE_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

async fn poll_loop(
    creds: models::LcuCredentials,
    state: SharedState,
    app_handle: tauri::AppHandle,
) {
    let rec = app_handle.state::<recorder::SharedRecorder>().inner().clone();
    let mut last_champion_id: i64 = 0;
    let mut last_draft_hash: u64 = 0;
    let mut base_build: Option<BaseBuild> = None;
    // A failed build fetch is tried again later: (failures so far, when).
    let mut build_retry: Option<(u32, std::time::Instant)> = None;
    let mut matchup_key: Option<(i64, i64)> = None;
    // The lane we advise for and its champions.
    let mut lanes: Option<LaneData> = None;
    let mut lanes_tried: Option<std::time::Instant> = None;
    // Read again on every champion select: both change between games.
    let mut mastery = std::collections::HashMap::new();
    let mut pickable = std::collections::HashSet::new();
    let mut build_tried: Option<std::time::Instant> = None;
    // Bounded retries for backfilling the post-game gold chart from the LCU.
    let mut timeline_backfill_tries: u32 = 0;
    // The ranked game whose LP change the client has not shown yet.
    let mut lp_pending: Option<(i64, u32)> = None;
    let mut refresh_due = false;
    // The game whose summary already uses the match's own timeline.
    let mut timeline_done: i64 = 0;
    // Re-fetches of an incomplete live-game roster, and when the last ran.
    let mut roster_refetches: u32 = 0;
    let mut last_roster_refetch: Option<std::time::Instant> = None;
    // When the whole state last went out during a game.
    let mut full_sent: Option<std::time::Instant> = None;
    // One notification per ready check; reset once the phase moves on, so a
    // declined check followed by a new one notifies again.
    let mut ready_check_notified = false;
    let mut failed_polls: u32 = 0;
    // Set from the end of a game until its stats are in.
    let mut stats_wait: Option<StatsWait> = None;

    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;

        let phase = match lcu::get_gameflow_phase(&creds).await {
            Ok(p) => {
                log::debug!("Phase: {}", p);
                failed_polls = 0;
                p
            }
            // One slow or dropped answer is not a closed client. Reconnecting
            // mid-game throws away the game's snapshots, so be sure first.
            Err(_) if failed_polls < 2 => {
                failed_polls += 1;
                continue;
            }
            Err(_) => {
                let mut s = state.lock().await;
                s.status = ConnectionStatus::Disconnected;
                s.champion_id = None;
                s.build = None;
                s.build_alternatives = None;
                s.team_items = None;
                s.suggested_build = None;
                s.build_picks = Default::default();
                s.matchup = None;
                s.counters.clear();
                s.draft = None;
                s.advice = None;
                let _ = app_handle.emit("app-state-changed", s.clone());
                break;
            }
        };

        // Back from the summary holds only while the client stays on its
        // post-game screen; the next game's summary opens as usual.
        if !after_game(&phase) {
            stats_wait = None;
            let mut s = state.lock().await;
            if s.post_game_dismissed {
                s.post_game_dismissed = false;
                // Back had already set the status that a finished game changes
                // below, so the new history and rank would never be fetched.
                refresh_due = true;
            }
        }

        // A game that ends without reaching EndOfGame (remake, reconnect
        // loop) must not leave the recording running into the lobby.
        let in_game = matches!(
            phase.as_str(),
            "GameStart" | "InProgress" | "PreEndOfGame" | "WaitingForStats" | "EndOfGame" | "Reconnect"
        );
        if !in_game {
            if recorder::is_recording(&rec) {
                let info = recording_info_without_stats(&*state.lock().await);
                finish_recording(&rec, &app_handle, info);
            }
            recorder::reset_game(&rec);
        }
        sync_recording_status(&state, &rec, &app_handle).await;

        if phase == "ReadyCheck" {
            // Only tells the player; accepting stays in the client (Riot's
            // policy forbids acting for the player).
            if !ready_check_notified {
                ready_check_notified = true;
                let enabled = state.lock().await.match_found_notify;
                if enabled && !main_window_focused(&app_handle) {
                    notify(&app_handle, "FogChamp", "Match found — accept in the client");
                }
            }
            continue;
        }
        ready_check_notified = false;

        if phase == "ChampSelect" {
            // Detect game mode + fetch ban suggestions on first tick
            let first_tick = state.lock().await.status != ConnectionStatus::ChampSelect;
            if first_tick {
                let mut is_aram_mode = false;
                if let Ok(queue) = lcu::get_current_queue(&creds).await {
                    // ARURF deals out champions too, and has no lane to advise for.
                    is_aram_mode = queue.is_aram() || queue.id == 900;
                    let mut s = state.lock().await;
                    s.game_mode = if is_aram_mode { "aram".to_string() } else { "classic".to_string() };
                }

                if !is_aram_mode {
                    let region = state.lock().await.region.clone();

                    if let Ok(session) = lcu::get_champ_select_session(&creds).await {
                        let my_pos = session.my_team.iter()
                            .find(|p| p.cell_id == session.local_player_cell_id)
                            .and_then(|p| p.assigned_position.clone())
                            .unwrap_or_default()
                            .to_lowercase();
                        let opgg_pos = map_position(&my_pos);

                        // Fetch ban suggestions (no lock held during HTTP)
                        if let Ok(bans) = opgg::fetch_ban_suggestions(&region, opgg_pos).await {
                            state.lock().await.ban_suggestions = bans;
                        }
                    }
                }
                mastery.clear();
                pickable.clear();
                lanes = None;
                lanes_tried = None;
                last_draft_hash = 0;
            }
            let is_aram = state.lock().await.game_mode == "aram";

            let session = match lcu::get_champ_select_session(&creds).await {
                Ok(s) => s,
                Err(_) => continue,
            };

            let (mut champion_id, position, champion_locked) = lcu::extract_champion_from_session(&session);
            let draft = lcu::extract_draft_state(&session);

            // The lane we advise for. Enemy lanes the client hides stay unknown.
            if !is_aram {
                let (region, my_lane) = {
                    let s = state.lock().await;
                    let assigned = draft.allies.iter().find(|a| a.is_local).map_or("", |a| a.position.as_str());
                    (s.region.clone(), if assigned.is_empty() { advisor::main_lane(&s.match_history).unwrap_or("mid") } else { map_position(assigned) })
                };
                let known = lanes.as_ref().is_some_and(|l| l.region == region && l.position == my_lane);
                if !known && lanes_tried.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(15)) {
                    lanes_tried = Some(std::time::Instant::now());
                    match opgg::fetch_lane(&region, my_lane).await {
                        Ok(champions) => {
                            lanes = Some(LaneData { region, position: my_lane, champions });
                            lanes_tried = None;
                        }
                        Err(e) => log::warn!("No lane data: {}", e),
                    }
                }
            }

            // If our hovered/intended champion got banned, drop the pick so the
            // stale build is cleared and pick recommendations come back. You can
            // never have a locked champion that is banned, so this only ever fires
            // on a pre-lock intent during the ban phase.
            if champion_id > 0
                && (draft.ally_bans.contains(&champion_id) || draft.enemy_bans.contains(&champion_id))
            {
                log::info!("Intended champion {} was banned; clearing pick state", champion_id);
                champion_id = 0;
                if last_champion_id != 0 {
                    last_champion_id = 0;
                    let mut s = state.lock().await;
                    s.champion_id = None;
                    s.build = None;
                    s.build_alternatives = None;
                    s.team_items = None;
                    s.suggested_build = None;
                    s.build_picks = Default::default();
                    s.matchup = None;
                    s.counters.clear();
                    let _ = app_handle.emit("app-state-changed", s.clone());
                }
            }

            // Check if ban phase is still active
            let ban_active = session.actions.iter().flatten()
                .any(|a| a.action_type == "ban" && !a.completed);

            // Hash draft state to detect changes
            let draft_hash = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                for a in &draft.allies { a.champion_id.hash(&mut hasher); }
                for e in &draft.enemies { (e.champion_id, &e.position).hash(&mut hasher); }
                for b in &draft.ally_bans { b.hash(&mut hasher); }
                for b in &draft.enemy_bans { b.hash(&mut hasher); }
                // Changes once when the lane data loads.
                lanes.as_ref().map(|l| l.position).hash(&mut hasher);
                hasher.finish()
            };

            // Update status
            {
                let mut s = state.lock().await;
                if s.status != ConnectionStatus::ChampSelect {
                    s.status = ConnectionStatus::ChampSelect;
                    s.viewing_past_match = false;
                    s.post_game = None;
                    notify(&app_handle, "FogChamp", "Champion Select has started!");
                }
                s.draft = Some(draft.clone());
                s.ban_phase_active = ban_active;
                s.champion_locked = champion_locked;
                let _ = app_handle.emit("app-state-changed", s.clone());

                // ARAM: update bench champion IDs (after emit so UI always updates)
                if is_aram && !session.bench_champion_ids.is_empty() {
                    let bench_changed = s.aram_bench.iter().map(|b| b.champion_id).collect::<Vec<_>>()
                        != session.bench_champion_ids;
                    if bench_changed {
                        let all_ids: Vec<i64> = session.bench_champion_ids.iter()
                            .chain(session.my_team.iter().map(|p| &p.champion_id))
                            .filter(|&&id| id > 0)
                            .copied()
                            .collect();
                        let region = s.region.clone();
                        drop(s);
                        // Try ARAM tier list, fallback to ranked tier list
                        let rates = match opgg::fetch_aram_win_rates(&region, &all_ids).await {
                            Ok(r) => r,
                            Err(_) => opgg::fetch_champion_win_rates(&region, "aram", &all_ids).await.unwrap_or_default(),
                        };
                        if !rates.is_empty() {
                            let mut s = state.lock().await;
                            s.aram_bench = all_ids.iter().map(|&id| {
                                models::AramBenchChampion {
                                    champion_id: id,
                                    win_rate: *rates.get(&id).unwrap_or(&0.0),
                                }
                            }).collect();
                            let _ = app_handle.emit("app-state-changed", s.clone());
                        }
                    }
                }
            }

            // If our champion changed, fetch build. A fetch that failed is
            // repeated for the same champion, or "Fetching optimal build"
            // would stay up for the rest of champion select.
            let champion_changed = champion_id != last_champion_id;
            let retry_due = build_retry.is_some_and(|(_, at)| std::time::Instant::now() >= at);
            if champion_id > 0 && (champion_changed || retry_due) {
                last_champion_id = champion_id;
                let failures = if champion_changed { 0 } else { build_retry.map_or(0, |(n, _)| n) };
                build_retry = None;
                if champion_changed {
                    log::info!("Champion detected: {} (position: {})", champion_id, position);
                } else {
                    log::info!("Fetching the build for {} again (attempt {})", champion_id, failures + 1);
                }

                if champion_changed {
                    let mut s = state.lock().await;
                    s.champion_id = Some(champion_id);
                    s.assigned_position = Some(position.clone());
                    s.build = None;
                s.build_alternatives = None;
                s.team_items = None;
                s.suggested_build = None;
                s.build_picks = Default::default();
                s.matchup = None;
                s.counters.clear();
                    let _ = app_handle.emit("app-state-changed", s.clone());
                }

                let (region, auto_apply, summoner_id) = {
                    let s = state.lock().await;
                    (s.region.clone(), s.auto_apply, s.summoner_id)
                };

                let opgg_pos = if is_aram { "aram" } else { map_position(&position) };

                match opgg::fetch_champion_data(&region, champion_id, opgg_pos).await {
                    Ok(result) => {
                        log::info!("Champion data fetched for {}", champion_id);
                        base_build = Some(BaseBuild {
                            champion_id,
                            position: opgg_pos.to_string(),
                            build: result.build.clone(),
                            profile: result.profile,
                            counter_games: result.counter_games,
                        });
                        matchup_key = None;
                        let (build, alts, team) = {
                            let mut s = state.lock().await;
                            s.suggested_build = Some(result.build);
                            s.build_alternatives = Some(result.alternatives);
                            combine_build(&mut s);
                            // Store counters with string keys for JSON serialization
                            s.counters = result.counters.iter()
                                .map(|(k, v)| (k.to_string(), *v))
                                .collect();
                            let _ = app_handle.emit("app-state-changed", s.clone());
                            (s.build.clone().unwrap(), s.build_alternatives.clone(), s.team_items.clone())
                        };

                        if auto_apply {
                            let _writing = WRITING.lock().await;
                            let build = current_build(&state, champion_id).await.unwrap_or(build);
                            if let Some(ref runes) = build.runes {
                                let name = rune_page_name(&creds, Some(champion_id), None).await;
                                if let Err(e) = lcu::apply_runes(&creds, runes, &name).await {
                                    log::warn!("Failed to apply runes: {}", e);
                                }
                            }
                            if let Some([s1, s2]) = build.summoner_spells {
                                if let Err(e) = lcu::apply_summoner_spells(&creds, s1, s2).await {
                                    log::warn!("Failed to apply spells: {}", e);
                                }
                            }
                            if let Some(sid) = summoner_id {
                                if let Err(e) = lcu::apply_item_set(&creds, sid, champion_id, &build, alts.as_ref(), team.as_ref()).await {
                                    log::warn!("Failed to apply items: {}", e);
                                }
                            }
                            log::info!("Auto-apply completed");
                        }
                    }
                    Err(e) => {
                        let wait = build_retry_delay(failures);
                        log::warn!("Failed to fetch champion data: {}; trying again in {} s", e, wait.as_secs());
                        build_retry = Some((failures + 1, std::time::Instant::now() + wait));
                    }
                }
            }

            if let Some(base) = base_build.as_ref().filter(|b| b.champion_id == champion_id && !is_aram) {
                refresh_matchup(&creds, &state, &app_handle, base, &draft, &mut matchup_key).await;
            }

            // If draft changed and we haven't locked in yet, generate recommendations
            if draft_hash != last_draft_hash {
                last_draft_hash = draft_hash;

                let region = state.lock().await.region.clone();
                // Get position from draft state (more reliable than assigned_position)
                let my_pos = draft.allies.iter()
                    .find(|a| a.is_local)
                    .map(|a| a.position.clone())
                    .unwrap_or_default();
                let opgg_pos = map_position(&my_pos);

                // Advise until the pick is locked in (hovering is not deciding).
                if let (false, false, Some(l)) = (champion_locked, is_aram, &lanes) {
                    if mastery.is_empty() {
                        match lcu::get_mastery(&creds).await {
                            Ok(m) => mastery = m,
                            Err(e) => log::warn!("No mastery data: {}", e),
                        }
                    }
                    if pickable.is_empty() {
                        match lcu::get_pickable_champions(&creds).await {
                            Ok(p) => pickable = p,
                            Err(e) => log::warn!("No list of pickable champions: {}", e),
                        }
                    }
                    let advice = pick_advice(&state, &draft, &region, l.position, &l.champions, &mastery, &pickable).await;
                    let mut s = state.lock().await;
                    // One number per matchup on screen: the build header reads this.
                    if let (Some(me), Some(them)) = (&advice.current, advice.opponent) {
                        s.counters.insert(them.to_string(), me.win_rate);
                    }
                    s.advice = Some(advice);
                    let _ = app_handle.emit("app-state-changed", s.clone());
                }

                // Fetch counters for visible enemies (even before we pick)
                let visible_enemies: Vec<(i64, String)> = draft.enemies.iter()
                    .filter(|e| e.champion_id > 0)
                    .map(|e| (e.champion_id, map_position(&e.position).to_string()))
                    .collect();

                if !visible_enemies.is_empty() && !is_aram {
                    let mut all_counters: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
                    for (enemy_id, enemy_pos) in &visible_enemies {
                        let pos = if enemy_pos.is_empty() { opgg_pos } else { enemy_pos.as_str() };
                        if let Ok(counters) = opgg::fetch_counters(&region, *enemy_id, pos).await {
                            // Store as "our WR vs this enemy" — invert the perspective
                            // counters contains enemy's WR against each champion
                            // We want: for each enemy, what's the average WR against them
                            let avg_wr = if counters.is_empty() { 0.5 } else {
                                counters.values().sum::<f64>() / counters.len() as f64
                            };
                            // avg_wr is the enemy's average WR against all champions
                            // So 1.0 - avg_wr is roughly "how beatable" the enemy is
                            all_counters.insert(enemy_id.to_string(), 1.0 - avg_wr);
                        }
                    }
                    if !all_counters.is_empty() {
                        let mut s = state.lock().await;
                        // Merge: only fill in entries we don't already have from the build's counter list.
                        // The build's counters are real per-matchup OP.GG data; all_counters is a generic
                        // "beatability" derivation. Real data should always win when available.
                        for (k, v) in all_counters {
                            s.counters.entry(k).or_insert(v);
                        }
                        let _ = app_handle.emit("app-state-changed", s.clone());
                    }

                    // Generate prediction if both teams have picks
                    if !visible_enemies.is_empty() {
                        let ally_champs: Vec<(i64, String)> = draft.allies.iter()
                            .filter(|a| a.champion_id > 0)
                            .map(|a| (a.champion_id, map_position(&a.position).to_string()))
                            .collect();

                        if !ally_champs.is_empty() {
                            match opgg::generate_prediction(&region, &ally_champs, &visible_enemies).await {
                                Ok(pred) => {
                                    let mut s = state.lock().await;
                                    s.prediction = Some(pred);
                                    let _ = app_handle.emit("app-state-changed", s.clone());
                                }
                                Err(e) => log::warn!("Failed to generate prediction: {}", e),
                            }
                        }
                    }
                }
            }
        } else if phase == "InProgress" || phase == "GameStart" {
            let (already_in_game, mut me, clock, record, encoder) = {
                let s = state.lock().await;
                let clock = s.live_game.as_ref()
                    .and_then(|lg| lg.live_data.as_ref())
                    .and_then(|ld| ld.polled_at.map(|t| (ld.game_time, t)));
                let me = lcu::LocalIdentity {
                    summoner_id: s.summoner_id,
                    puuid: s.summoner_puuid.clone(),
                    name: s.summoner_name.clone().unwrap_or_default(),
                    champion_id: s.champion_id,
                };
                (s.status == ConnectionStatus::InGame, me, clock, s.record_games && recorder::SUPPORTED,
                 recorder::Encoder::from_setting(&s.video_encoder, s.gpu_encoder_failed))
            };
            let my_name = me.name.clone();
            if record {
                let (rec, app) = (rec.clone(), app_handle.clone());
                let gpu_failed = tokio::task::spawn_blocking(move || recorder::tick(&rec, &app, clock, encoder)).await.unwrap_or(false);
                if gpu_failed {
                    let mut s = state.lock().await;
                    if !s.gpu_encoder_failed {
                        log::warn!("recording: the graphics card's encoder failed; \"auto\" uses the processor from now on");
                        s.gpu_encoder_failed = true;
                        save_config(&app_handle, &s);
                        let _ = app_handle.emit("app-state-changed", s.clone());
                    }
                }
            }
            if !already_in_game {
                // The client sometimes gives no summoner id or name right
                // after it starts; ask again before the roster needs them.
                if me.summoner_id.is_none() || me.name.is_empty() {
                    if let Ok(summoner) = lcu::get_current_summoner(&creds).await {
                        let mut s = state.lock().await;
                        if let Some(id) = summoner.summoner_id { s.summoner_id = Some(id); me.summoner_id = Some(id); }
                        if let Some(n) = summoner.game_name.clone().or(summoner.display_name.clone()).filter(|n| !n.is_empty()) {
                            s.summoner_name = Some(n.clone());
                            me.name = n;
                        }
                        if let Some(p) = summoner.puuid.clone().filter(|p| !p.is_empty()) {
                            s.summoner_puuid = Some(p.clone());
                            me.puuid = Some(p);
                        }
                    }
                }
                // Back in the same game, after a reconnect or a restart of the
                // client: go on with what was followed so far. Reading it again
                // would start the gold, the mistakes and the phases from zero.
                let game_id = lcu::get_current_game_id(&creds).await.unwrap_or(0);
                {
                    let mut s = state.lock().await;
                    if s.live_game.as_ref().is_some_and(|g| same_game(g, game_id)) {
                        s.status = ConnectionStatus::InGame;
                        forget_draft(&mut s);
                        last_champion_id = 0;
                        last_draft_hash = 0;
                        let _ = app_handle.emit("app-state-changed", s.clone());
                        log::info!("Back in the same game: going on with its data");
                        continue;
                    }
                }
                // Fetch live game info once on transition
                match lcu::get_live_game(&creds, &me).await {
                    Ok(mut live) => {
                        let mut s = state.lock().await;
                        // Preserve build into live game state for power spike alerts
                        live.recommended_build = s.build.clone();
                        live.recommended_alternatives = s.build_alternatives.clone();
                        s.status = ConnectionStatus::InGame;
                        s.live_game = Some(live);
                        roster_refetches = 0;
                        last_roster_refetch = Some(std::time::Instant::now());
                        forget_draft(&mut s);
                        last_champion_id = 0;
                        last_draft_hash = 0;
                        let _ = app_handle.emit("app-state-changed", s.clone());
                        log::info!("Live game info loaded");
                    }
                    Err(e) => log::warn!("Failed to fetch live game: {}", e),
                }
            } else {
                // Poll live client data API for real-time stats. Asked before
                // taking the lock: the overlay's TAB check needs it 20x a second.
                let answer = lcu::fetch_live_data().await;
                let main_open = main_window_open(&app_handle);
                let mut s = state.lock().await;
                match (answer, s.live_game.as_mut()) {
                    (Ok((raw, polled_at)), Some(live)) => {
                        lcu::apply_live_data(live, &raw, polled_at, &my_name);
                        // Everything now and then, should a window have missed
                        // a change.
                        if full_sent.is_none_or(|t| t.elapsed() >= FULL_STATE_EVERY) {
                            full_sent = Some(std::time::Instant::now());
                            let _ = app_handle.emit("app-state-changed", s.clone());
                        } else {
                            emit_live(&app_handle, live, main_open);
                        }
                    }
                    (Err(e), _) => log::debug!("Live client poll: {}", e),
                    _ => {}
                }
                // Opened after champion select: there is no build to carry over.
                let pick = if s.live_game.as_ref().is_some_and(|lg| lg.recommended_build.is_none()) { my_pick(&s) } else { None };
                let region = s.region.clone();
                // The roster is fetched once, at GameStart, and the LCU
                // session sometimes lists a team short then (an enemy top
                // laner went missing for a whole game). Re-fetch while the
                // game itself reports more players, or one side is short.
                let short = s.live_game.as_ref().is_some_and(|lg| {
                    let have = lg.allies.len() + lg.enemies.len();
                    let roster = lg.live_data.as_ref().map(|d| d.roster_size).unwrap_or(0);
                    have < roster.max(2 * lg.allies.len().max(lg.enemies.len()))
                });
                drop(s);
                if let Some((champion_id, lane)) = pick.filter(|_| build_tried.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(30))) {
                    build_tried = Some(std::time::Instant::now());
                    match opgg::fetch_champion_data(&region, champion_id, lane).await {
                        Ok(data) => {
                            let mut s = state.lock().await;
                            if let Some(lg) = s.live_game.as_mut() {
                                lg.recommended_build = Some(data.build);
                                lg.recommended_alternatives = Some(data.alternatives);
                                log::info!("Build for the running game: {} {}", champion_id, lane);
                            }
                            let _ = app_handle.emit("app-state-changed", s.clone());
                        }
                        Err(e) => log::warn!("No build for the running game: {}", e),
                    }
                }
                let due = last_roster_refetch.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(15));
                if short && due && roster_refetches < 8 {
                    roster_refetches += 1;
                    last_roster_refetch = Some(std::time::Instant::now());
                    match lcu::get_live_game(&creds, &me).await {
                        Ok(fresh) => {
                            let mut s = state.lock().await;
                            if let Some(ref mut live) = s.live_game {
                                let (before, after) = (live.allies.len() + live.enemies.len(), fresh.allies.len() + fresh.enemies.len());
                                log::info!("Live roster re-fetch {}: {} -> {} players", roster_refetches, before, after);
                                if after > before {
                                    live.allies = fresh.allies;
                                    live.enemies = fresh.enemies;
                                    let _ = app_handle.emit("app-state-changed", s.clone());
                                }
                            }
                        }
                        Err(e) => log::warn!("Live roster re-fetch failed: {}", e),
                    }
                }
            }
        } else if after_game(&phase) {
            // Nothing below holds the lock while it waits for the client.
            let (opening, live_game_id) = {
                let s = state.lock().await;
                (summary_due(&s.status, s.post_game_dismissed, s.live_game.is_some()),
                 s.live_game.as_ref().map_or(0, |g| g.game_id))
            };
            if opening {
                // Transition into post-game: fetch stats once
                let wait = stats_wait.get_or_insert_with(StatsWait::new);
                match wait.stats(&creds, live_game_id).await {
                    Some(mut stats) => {
                        let s = state.lock().await;
                        // Compute phase stats and gold timeline from live game snapshots
                        let start_ranks = s.live_game.as_ref().and_then(|g| start_ranks::from_live(g, &stats));
                        if let Some(ref live_game) = s.live_game {
                            if let Some(ref live_data) = live_game.live_data {
                                if !live_data.snapshots.is_empty() {
                                    log::info!("Computing phase stats from {} snapshots", live_data.snapshots.len());
                                    for team in &mut stats.teams {
                                        for player in &mut team.players {
                                            let phases = lcu::compute_phase_stats(&live_data.snapshots, &player.summoner_name);
                                            // Match history has its own, with real gold.
                                            if !phases.is_empty() && player.phase_stats.is_empty() {
                                                player.phase_stats = phases;
                                            }
                                        }
                                    }
                                    // Gold timeline and death impacts
                                    let ally_names: Vec<String> = live_game.allies.iter().map(|p| p.summoner_name.clone()).collect();
                                    let enemy_names: Vec<String> = live_game.enemies.iter().map(|p| p.summoner_name.clone()).collect();
                                    let champions: std::collections::HashMap<String, i64> = live_game.allies.iter()
                                        .chain(live_game.enemies.iter())
                                        .map(|p| (p.summoner_name.clone(), p.champion_id))
                                        .collect();
                                    let (timeline, deaths) = lcu::compute_gold_timeline(&live_data.snapshots, &ally_names, &enemy_names, &champions);
                                    if stats.gold_timeline.is_empty() {
                                        stats.gold_timeline = timeline;
                                        stats.death_events = deaths;
                                    }
                                }
                            }
                        }
                        drop(s);
                        match start_ranks {
                            Some(ranks) => {
                                start_ranks::apply(&mut stats, &ranks);
                                start_ranks::remember(&app_handle, ranks);
                            }
                            None => start_ranks::restore(&app_handle, &mut stats),
                        }
                        // No snapshots (app started mid-game, or Live Client
                        // Data never answered) means an empty chart. The LCU
                        // has the real timeline — try it now, and keep retrying
                        // below, since the match is indexed a few seconds after
                        // the game ends.
                        if stats.gold_timeline.is_empty() && stats.game_id > 0 {
                            match lcu::get_gold_timeline_for_game(&creds, stats.game_id).await {
                                Ok(timeline) => {
                                    timeline.apply_to(&mut stats);
                                    timeline_done = stats.game_id;
                                    log::info!("Gold timeline backfilled from LCU at post-game transition");
                                }
                                Err(e) => log::info!("Gold timeline not ready yet: {}", e),
                            }
                        }
                        let current_queue = lcu::get_current_queue(&creds).await.map(|q| q.id).unwrap_or(0);
                        let mut s = state.lock().await;
                        // An older match the player has open stays on screen.
                        let browsing = s.status == ConnectionStatus::PostGame && s.viewing_past_match;
                        stats.mistakes = detect_mistakes(&s);
                        timeline_backfill_tries = 0;
                        // The queue comes from the gameflow session, falling back
                        // to the one seen when the game started in case it is gone
                        // by EndOfGame.
                        let queue_id = if current_queue > 0 {
                            current_queue
                        } else {
                            s.live_game.as_ref().map(|g| g.queue_id).unwrap_or(0)
                        };
                        let followed = s.live_game.as_ref().and_then(|g| g.live_data.as_ref())
                            .is_some_and(|ld| mistakes::covers(&ld.trace, stats.game_duration_secs));
                        if followed && GOAL_QUEUES.contains(&queue_id) {
                            if let Some(game) = game_mistakes(&stats) {
                                remember_mistakes(&mut s.mistake_history, game);
                                save_config(&app_handle, &s);
                            }
                        }
                        // Check the game against the active goal.
                        if let Some(goal) = s.game_goal.clone() {
                            let seen = s.goal_history.iter().any(|o| o.game_id == stats.game_id);
                            if GOAL_QUEUES.contains(&queue_id) && !seen {
                                if let Some(outcome) = evaluate_goal(&goal, &stats, queue_id, followed) {
                                    log::info!("Goal {} {}: {} ({})", outcome.metric, outcome.target, outcome.value, if outcome.met { "met" } else { "missed" });
                                    s.goal_history.push(outcome);
                                    let excess = s.goal_history.len().saturating_sub(config::GOAL_HISTORY_MAX);
                                    s.goal_history.drain(..excess);
                                    save_config(&app_handle, &s);
                                }
                            }
                        }
                        add_to_history(stats.game_id, &creds, &state, &app_handle);
                        lp_pending = (queue_id == RANKED_SOLO && stats.game_id > 0).then_some((stats.game_id, 0));
                        if recorder::is_recording(&rec) {
                            let info = recording_info(&s, Some(&stats));
                            finish_recording(&rec, &app_handle, info);
                        }
                        if !browsing {
                            s.status = ConnectionStatus::PostGame;
                            s.viewing_past_match = false;
                            s.post_game = Some(stats);
                        }
                        stats_wait = None;
                        s.live_game = None; // Clean up after consuming snapshots
                        s.champion_id = None;
                        s.build = None;
                s.build_alternatives = None;
                s.team_items = None;
                s.suggested_build = None;
                s.build_picks = Default::default();
                s.matchup = None;
                s.counters.clear();
                        s.draft = None;
                        s.advice = None;
                        last_champion_id = 0;
                        last_draft_hash = 0;
                        let _ = app_handle.emit("app-state-changed", s.clone());
                        log::info!("Post-game stats loaded");
                    }
                    None => {
                        if wait.since.elapsed() >= RECORDING_WAIT && recorder::is_recording(&rec) {
                            log::warn!("recording: saved without the game's stats, which have not come");
                            let info = recording_info_without_stats(&*state.lock().await);
                            finish_recording(&rec, &app_handle, info);
                        }
                    }
                }
            } else {
                // Already in post-game. Retry until the LCU has indexed the
                // match: its timeline has real gold, where the live data only
                // has item values.
                let pending = state.lock().await.post_game.as_ref()
                    .filter(|p| p.game_id > 0 && p.game_id != timeline_done)
                    .map(|p| p.game_id);
                if let Some(game_id) = pending.filter(|_| timeline_backfill_tries < 15) {
                    timeline_backfill_tries += 1;
                    if let Ok(timeline) = lcu::get_gold_timeline_for_game(&creds, game_id).await {
                        if !timeline.gold.is_empty() {
                            timeline_done = game_id;
                            let mut s = state.lock().await;
                            // Another match may have been opened meanwhile.
                            if let Some(pg) = s.post_game.as_mut().filter(|p| p.game_id == game_id) {
                                timeline.apply_to(pg);
                            }
                            let _ = app_handle.emit("app-state-changed", s.clone());
                            log::info!("Gold timeline backfilled after {} tries", timeline_backfill_tries);
                            fill_recording_gold(&app_handle, &creds);
                        }
                    }
                }
                if let Some((game_id, tries)) = lp_pending {
                    lp_pending = (tries + 1 < LP_TRIES).then_some((game_id, tries + 1));
                    if let Ok(ranked) = lcu::get_ranked_stats(&creds).await {
                        let mut s = state.lock().await;
                        if record_lp(&mut s.lp_history, &ranked, Some(game_id)) {
                            log::info!("LP after the game: {} {} {} (try {})", ranked.tier, ranked.rank, ranked.lp, tries + 1);
                            lp_pending = None;
                            s.ranked = Some(ranked);
                            save_config(&app_handle, &s);
                            let _ = app_handle.emit("app-state-changed", s.clone());
                        }
                    }
                }
            }
        } else {
            let mut s = state.lock().await;
            // When viewing a past match, only interrupt for important phases
            if s.viewing_past_match {
                drop(s);
                continue;
            }
            if s.status != ConnectionStatus::Connected || refresh_due {
                refresh_due = false;
                s.status = ConnectionStatus::Connected;
                s.champion_id = None;
                s.champion_name = None;
                s.assigned_position = None;
                s.build = None;
                s.build_alternatives = None;
                s.team_items = None;
                s.suggested_build = None;
                s.build_picks = Default::default();
                s.matchup = None;
                s.counters.clear();
                s.draft = None;
                s.advice = None;
                s.post_game = None;
                // A game that ended without a summary.
                let ended = s.live_game.as_ref().map_or(0, |g| g.game_id);
                // Keep live_game until post-game has consumed snapshots
                if s.live_game.as_ref().and_then(|lg| lg.live_data.as_ref()).map(|ld| ld.snapshots.is_empty()).unwrap_or(true) {
                    s.live_game = None;
                }
                s.game_mode = "classic".to_string();
                last_champion_id = 0;
                last_draft_hash = 0;
                timeline_backfill_tries = 0;
                // Refresh match history and ranked stats (delay for API indexing)
                drop(s);
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                let (history, ranked) = tokio::join!(lcu::get_match_history(&creds), lcu::get_ranked_stats(&creds));
                let mut s = state.lock().await;
                if let Ok(history) = history {
                    relink_recordings(&app_handle, &history);
                        fill_recording_gold(&app_handle, &creds);
                    set_match_history(&mut s, history);
                }
                if let Ok(ranked) = ranked {
                    if record_lp(&mut s.lp_history, &ranked, None) {
                        save_config(&app_handle, &s);
                    }
                    s.ranked = Some(ranked);
                }
                remember_player(&app_handle, &s);
                let _ = app_handle.emit("app-state-changed", s.clone());
                drop(s);
                add_to_history(ended, &creds, &state, &app_handle);
            }
        }
    }
}

#[tauri::command]
async fn apply_build_now(state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let _writing = WRITING.lock().await;
    let (build, alts, team, summoner_id, champion_id, opponent_id) = {
        let s = state.lock().await;
        let build = s.build.clone().ok_or("No build available")?;
        (build, s.build_alternatives.clone(), s.team_items.clone(), s.summoner_id, s.champion_id,
         s.matchup.as_ref().map(|m| m.opponent_id))
    };
    if let Some(ref runes) = build.runes {
        let name = rune_page_name(&creds, champion_id, opponent_id).await;
        lcu::apply_runes(&creds, runes, &name).await?;
    }
    if let Some([s1, s2]) = build.summoner_spells {
        lcu::apply_summoner_spells(&creds, s1, s2).await?;
    }
    if let (Some(sid), Some(cid)) = (summoner_id, champion_id) {
        lcu::apply_item_set(&creds, sid, cid, &build, alts.as_ref(), team.as_ref()).await?;
    }
    Ok(())
}

/// The player clicked an option in champion select: put it in the build and in
/// the client, also with auto-apply off. `index` is a place in
/// `build_alternatives`; without one it goes back to the suggested option.
#[tauri::command]
async fn select_build_option(
    category: String,
    index: Option<usize>,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    use build_picks::Part;
    use std::sync::atomic::{AtomicU64, Ordering};
    // Newest click per part: only that one is written.
    static LATEST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

    let (part, ticket) = {
        let mut s = state.lock().await;
        let alts = s.build_alternatives.clone().ok_or("The options are gone")?;
        let part = s.build_picks.pick(&category, index, &alts)?;
        combine_build(&mut s);
        let _ = app_handle.emit("app-state-changed", s.clone());
        (part, LATEST[part as usize].fetch_add(1, Ordering::SeqCst) + 1)
    };

    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let _writing = WRITING.lock().await;
    if LATEST[part as usize].load(Ordering::SeqCst) != ticket {
        return Ok(());
    }
    let (build, alts, team, summoner_id, champion_id, opponent) = {
        let s = state.lock().await;
        let build = s.build.clone().ok_or("Champion select is over")?;
        (build, s.build_alternatives.clone(), s.team_items.clone(), s.summoner_id, s.champion_id, s.matchup.as_ref().map(|m| m.opponent_id))
    };
    let done = match part {
        Part::Runes => match &build.runes {
            Some(runes) => {
                let name = rune_page_name(&creds, champion_id, opponent).await;
                lcu::apply_runes(&creds, runes, &name).await
            }
            None => Ok(()),
        },
        Part::Spells => match build.summoner_spells {
            Some([d, f]) => lcu::apply_summoner_spells(&creds, d, f).await,
            None => Ok(()),
        },
        Part::ItemSet => match (summoner_id, champion_id) {
            (Some(sid), Some(cid)) => lcu::apply_item_set(&creds, sid, cid, &build, alts.as_ref(), team.as_ref()).await,
            _ => Err("The client has not said who you are yet".to_string()),
        },
    };
    match &done {
        Ok(()) => log::info!("Chosen in champion select: {} {:?}", category, index),
        Err(e) => log::warn!("Could not put the chosen {} in the client: {}", category, e),
    }
    done
}

#[tauri::command]
async fn set_tts_enabled(
    enabled: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.tts_enabled = enabled;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

#[tauri::command]
async fn set_match_found_notify(
    enabled: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.match_found_notify = enabled;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// Whether closing the window keeps the app in the tray (Windows).
#[tauri::command]
async fn set_close_to_tray(
    enabled: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    tray::set_keep(enabled);
    let mut s = state.lock().await;
    s.close_to_tray = enabled;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// Whether CS and gold per minute stay on screen during the game.
#[tauri::command]
async fn set_live_stats(
    enabled: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.live_stats = enabled;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// What the small in-game box shows, where, and how big.
#[tauri::command]
async fn set_mini_box(
    stats: Vec<String>,
    position: String,
    scale: f64,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    // In the fixed order, whatever order they were picked in.
    let stats: Vec<String> = config::MINI_STATS.iter()
        .filter(|k| stats.iter().any(|s| s == *k))
        .map(|k| k.to_string())
        .collect();
    if stats.is_empty() {
        return Err("Pick at least one".to_string());
    }
    if !["same", "custom"].contains(&position.as_str()) && !config::OVERLAY_POSITIONS.contains(&position.as_str()) {
        return Err(format!("Invalid position: {}", position));
    }
    let mut s = state.lock().await;
    s.mini_stats = stats;
    s.mini_position = position;
    s.mini_scale = config::clamp_mini_scale(scale);
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    move_overlay(&app_handle, &s)
}

/// The player's own spot for the small box, which goes there.
#[tauri::command]
async fn set_mini_spot(x: f64, y: f64, state: tauri::State<'_, SharedState>, app_handle: tauri::AppHandle) -> Result<(), String> {
    if !x.is_finite() || !y.is_finite() {
        return Err("Invalid spot".to_string());
    }
    let mut s = state.lock().await;
    s.mini_spot = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)];
    s.mini_position = "custom".to_string();
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    move_overlay(&app_handle, &s)
}

#[tauri::command]
async fn set_compare_rank(
    rank: String,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if rank != "own" && !config::TIERS.contains(&rank.as_str()) {
        return Err(format!("Invalid rank: {}", rank));
    }
    let mut s = state.lock().await;
    s.compare_rank = rank;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

#[tauri::command]
async fn set_flash_key(
    key: String,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if !matches!(key.as_str(), "auto" | "D" | "F" | "off") {
        return Err(format!("Invalid flash key: {}", key));
    }
    let mut s = state.lock().await;
    s.flash_key = key;
    orient_build_spells(&mut s);
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// Sets the per-game goal, or clears it when `metric` is None. Past outcomes
/// are kept either way; the lobby shows the ones for the active metric.
#[tauri::command]
async fn set_game_goal(
    metric: Option<String>,
    target: Option<f64>,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let goal = match metric {
        None => None,
        Some(metric) => {
            if !config::GOAL_METRICS.contains(&metric.as_str()) {
                return Err(format!("Invalid goal metric: {}", metric));
            }
            let target = target.filter(|t| t.is_finite() && *t >= 0.0).ok_or("Invalid goal target")?;
            Some(config::GameGoal { metric, target })
        }
    };
    let mut s = state.lock().await;
    s.game_goal = goal;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// `test` plays even while the cues are off.
#[tauri::command]
async fn speak(text: String, test: Option<bool>, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let (enabled, volume) = {
        let s = state.lock().await;
        (s.tts_enabled || test == Some(true), s.cue_volume)
    };
    if enabled {
        tts::speak(&text, volume);
    }
    Ok(())
}

#[tauri::command]
async fn set_cue_volume(
    volume: u8,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.cue_volume = volume.min(100);
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// What encodes recordings. Choosing again gives the graphics card a new try.
#[tauri::command]
async fn set_video_encoder(
    encoder: String,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if !["auto", "gpu", "cpu"].contains(&encoder.as_str()) {
        return Err("Unknown encoder".into());
    }
    let mut s = state.lock().await;
    s.video_encoder = encoder;
    s.gpu_encoder_failed = false;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// The controls over a recording have faded. Elsewhere the page can do this.
#[tauri::command]
fn hide_cursor(app_handle: tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    overlay_macos::hide_cursor(&app_handle);
    #[cfg(not(target_os = "macos"))]
    let _ = app_handle;
}

/// How much room recordings may take. Counts from the end of the next game: a
/// wrong click deletes nothing.
#[tauri::command]
async fn set_recordings_space(
    gb: u32,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if !recorder::SPACE_CHOICES.contains(&gb) {
        return Err(format!("Not a choice: {gb} GB"));
    }
    let mut s = state.lock().await;
    s.recordings_gb = gb;
    recorder::SPACE_GB.store(gb, std::sync::atomic::Ordering::Relaxed);
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

/// HEVC or H.264 for recordings on a Mac, from the next game on.
#[tauri::command]
async fn set_smaller_files(
    enabled: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.smaller_files = enabled;
    recorder::SMALLER_FILES.store(enabled, std::sync::atomic::Ordering::Relaxed);
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    Ok(())
}

#[tauri::command]
async fn pick_champion(champion_id: i64) -> Result<(), String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let session = lcu::get_champ_select_session(&creds).await?;

    // Log all actions for debugging
    for (gi, group) in session.actions.iter().enumerate() {
        for action in group {
            if action.actor_cell_id == session.local_player_cell_id {
                log::info!(
                    "My action[{}]: id={} type={} champ={} completed={} inProgress={}",
                    gi, action.id, action.action_type, action.champion_id, action.completed, action.is_in_progress
                );
            }
        }
    }

    let action_id = lcu::find_my_action(&session, "pick")
        .ok_or("No active pick action — it's not your turn to pick")?;

    lcu::select_champion(&creds, action_id, champion_id).await
}

#[tauri::command]
async fn ban_champion(champion_id: i64) -> Result<(), String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let session = lcu::get_champ_select_session(&creds).await?;

    for (gi, group) in session.actions.iter().enumerate() {
        for action in group {
            if action.actor_cell_id == session.local_player_cell_id {
                log::info!(
                    "My ban action[{}]: id={} type={} champ={} completed={} inProgress={}",
                    gi, action.id, action.action_type, action.champion_id, action.completed, action.is_in_progress
                );
            }
        }
    }

    let action_id = lcu::find_my_action(&session, "ban")
        .ok_or("No active ban action — it's not your turn to ban")?;

    lcu::select_champion(&creds, action_id, champion_id).await
}

#[derive(serde::Serialize)]
struct PlayerProfile {
    name: String,
    rank: String,
    matches: Vec<models::MatchHistoryEntry>,
}

#[tauri::command]
async fn view_player_profile(puuid: String) -> Result<PlayerProfile, String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let c1 = creds.clone();
    let c2 = creds.clone();
    let p1 = puuid.clone();
    let p2 = puuid.clone();

    let (name, rank, matches) = tokio::join!(
        lcu::get_summoner_name_by_puuid(&c1, &p1),
        lcu::get_player_rank(&c2, &p2),
        lcu::get_player_match_history(&creds, &puuid),
    );

    Ok(PlayerProfile {
        name,
        rank,
        matches: matches.unwrap_or_default(),
    })
}

#[tauri::command]
async fn view_match_details(
    game_id: i64,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let mut stats = lcu::get_match_details(&creds, game_id).await?;
    start_ranks::restore(&app_handle, &mut stats);

    let mut s = state.lock().await;
    s.post_game = Some(stats);
    s.status = models::ConnectionStatus::PostGame;
    s.viewing_past_match = true;
    let _ = app_handle.emit("app-state-changed", s.clone());
    Ok(())
}

#[tauri::command]
async fn launch_league() -> Result<(), String> {
    launch::league()
}

/// The scoreboard of a past game without ranks and timeline, for the rows on
/// Home and Match history.
#[tauri::command]
async fn get_match_board(game_id: i64) -> Result<models::PostGameStats, String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    Ok(lcu::get_match_board(&creds, game_id).await?.0)
}

/// The post-game screen of a past game, without opening it: it is shown under
/// the recording.
#[tauri::command]
async fn get_match_scoreboard(game_id: i64, app_handle: tauri::AppHandle) -> Result<models::PostGameStats, String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let mut stats = lcu::get_match_details(&creds, game_id).await?;
    start_ranks::restore(&app_handle, &mut stats);
    Ok(stats)
}

/// All matchup notes, keyed "{myChampionId}:{enemyChampionId}".
#[tauri::command]
async fn get_matchup_notes(app_handle: tauri::AppHandle) -> Result<std::collections::HashMap<String, String>, String> {
    Ok(config::load(&app_handle).matchup_notes)
}

/// Saves (or, when blank, deletes) the note for one matchup. Returns the
/// updated map so the frontend never has to merge it itself.
#[tauri::command]
async fn set_matchup_note(
    champion_id: i64,
    enemy_champion_id: i64,
    text: String,
    app_handle: tauri::AppHandle,
) -> Result<std::collections::HashMap<String, String>, String> {
    if champion_id <= 0 || enemy_champion_id <= 0 {
        return Err("Invalid champion".to_string());
    }
    let text: String = text.trim().chars().take(1000).collect();
    let key = matchups::note_key(champion_id, enemy_champion_id);
    let cfg = config::update(&app_handle, |cfg| {
        if text.is_empty() {
            cfg.matchup_notes.remove(&key);
        } else {
            cfg.matchup_notes.insert(key, text);
        }
    })?;
    Ok(cfg.matchup_notes)
}

/// The player's own record with a champion against an enemy champion, from
/// the match history already loaded into state.
#[tauri::command]
async fn get_matchup_record(
    champion_id: i64,
    enemy_champion_id: i64,
    state: tauri::State<'_, SharedState>,
) -> Result<models::MatchupRecord, String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let history = state.lock().await.match_history.clone();
    Ok(matchups::record(&creds, &history, champion_id, enemy_champion_id).await)
}

#[tauri::command]
async fn swap_aram_bench(champion_id: i64) -> Result<(), String> {
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    lcu::swap_bench_champion(&creds, champion_id).await
}

#[tauri::command]
async fn back_to_lobby(
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.status = models::ConnectionStatus::Connected;
    s.post_game = None;
    s.viewing_past_match = false;
    // Otherwise the poll loop, seeing the client still on its post-game
    // screen, fetches the stats again and reopens the summary within a second.
    s.post_game_dismissed = true;
    let _ = app_handle.emit("app-state-changed", s.clone());
    Ok(())
}

fn clamp_overlay_scale(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.6, 2.0) } else { 1.0 }
}

fn clamp_overlay_opacity(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.3, 1.0) } else { 0.9 }
}

/// Overlay size and card background opacity, saved with the other settings.
#[tauri::command]
async fn set_overlay_style(
    scale: f64,
    opacity: f64,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let mut s = state.lock().await;
    s.overlay_scale = clamp_overlay_scale(scale);
    s.overlay_opacity = clamp_overlay_opacity(opacity);
    save_config(&app_handle, &s);
    let _ = app_handle.emit("app-state-changed", s.clone());
    Ok(())
}

/// Items against the enemy team, computed in champ select by the frontend
/// (the Threats panel's analysis). Stored for every later item set write and,
/// with auto-apply on, written into the current item set right away.
#[tauri::command]
async fn set_team_items(
    label: String,
    items: Vec<i64>,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let team = if items.is_empty() { None } else { Some(models::TeamItems { label, items }) };
    let (summoner_id, champion_id, build, alts) = {
        let mut s = state.lock().await;
        if s.team_items == team {
            return Ok(());
        }
        s.team_items = team.clone();
        let _ = app_handle.emit("app-state-changed", s.clone());
        if !s.auto_apply {
            return Ok(());
        }
        (s.summoner_id, s.champion_id, s.build.clone(), s.build_alternatives.clone())
    };
    let (Some(sid), Some(cid), Some(build)) = (summoner_id, champion_id, build) else { return Ok(()) };
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let _writing = WRITING.lock().await;
    let build = current_build(&state, cid).await.unwrap_or(build);
    lcu::apply_item_set(&creds, sid, cid, &build, alts.as_ref(), team.as_ref()).await
}

#[derive(serde::Deserialize)]
struct PoolChampion {
    champion_id: i64,
    /// Match-history position: TOP / JUNGLE / MIDDLE / BOTTOM / UTILITY.
    position: String,
}

/// Write item sets for several champions ahead of time (the lobby's champion
/// pool), so they are there even when FogChamp is not running in champ select.
/// One OP.GG request per champion, then a single item set write.
#[tauri::command]
async fn write_pool_item_sets(
    champions: Vec<PoolChampion>,
    state: tauri::State<'_, SharedState>,
) -> Result<usize, String> {
    let (summoner_id, region) = {
        let s = state.lock().await;
        (s.summoner_id, s.region.clone())
    };
    let sid = summoner_id.ok_or("Not connected to the League client")?;
    let creds = lcu::read_lockfile().ok_or("League client not found")?;
    let mut sets = vec![];
    let mut seen = std::collections::HashSet::new();
    for c in champions.into_iter().take(10) {
        if c.champion_id <= 0 || !seen.insert(c.champion_id) {
            continue;
        }
        let pos = map_position(&c.position.to_lowercase());
        match opgg::fetch_champion_data(&region, c.champion_id, pos).await {
            Ok(result) => {
                let name = lcu::champion_name(&creds, c.champion_id).await;
                let set = lcu::build_item_set(c.champion_id, name.as_deref(), &result.build, Some(&result.alternatives), None);
                sets.push((c.champion_id, set));
            }
            Err(e) => log::warn!("Pool item set for {} skipped: {}", c.champion_id, e),
        }
    }
    if sets.is_empty() {
        return Err("No builds could be fetched from OP.GG".to_string());
    }
    lcu::write_item_sets(&creds, sid, sets).await
}

/// Overlay width in logical pixels (matches `.overlay` in App.css).
const OVERLAY_WIDTH: f64 = 340.0;

/// The size last asked for by the small box and by the whole overlay, in logical
/// pixels. macOS resizes a moment later, so reading it back gives the old one.
static OVERLAY_SIZES: std::sync::Mutex<[Option<(f64, f64)>; 2]> = std::sync::Mutex::new([None, None]);

/// What `keep_overlay` remembers between two looks.
struct OverlayKeeper {
    keeper: overlay_place::Keeper,
    asked: Option<std::time::Instant>,
    screen: Option<overlay_place::Rect>,
}

static OVERLAY_KEEPER: std::sync::Mutex<OverlayKeeper> =
    std::sync::Mutex::new(OverlayKeeper { keeper: overlay_place::Keeper::new(), asked: None, screen: None });

/// Puts the overlay window where it belongs on the screen as it is now, if it is
/// not there already. Runs on the main thread, so one look is never mixed with
/// another and what it reads belongs together.
fn keep_overlay(window: &tauri::WebviewWindow, full: bool, position: &str, spot: [f64; 2]) {
    use overlay_place::Rect;
    // The main display, where the window starts and League opens. Not the one the
    // window is on: a box past the edge would count as being on the next one.
    let monitor = window.primary_monitor().ok().flatten().or_else(|| window.current_monitor().ok().flatten());
    let (Some(monitor), Ok(scale), Ok(at), Ok(size)) =
        (monitor, window.scale_factor(), window.outer_position(), window.inner_size()) else { return };
    let rect = |x: i32, y: i32, w: u32, h: u32, by: f64| Rect {
        x: f64::from(x) / by, y: f64::from(y) / by, w: f64::from(w) / by, h: f64::from(h) / by,
    };
    // While AppKit has not yet noticed that a game changed the display, its
    // windows land that much too high. Known beforehand, the overlay is right
    // from the first frame, not only once it was seen beside its place.
    #[cfg(target_os = "macos")]
    let lag = overlay_macos::screen_lag();
    #[cfg(not(target_os = "macos"))]
    let lag = 0.0;
    let screen = rect(monitor.position().x, monitor.position().y, monitor.size().width, monitor.size().height, monitor.scale_factor());
    let now = rect(at.x, at.y, size.width, size.height, scale);
    let now = Rect { y: now.y - lag, ..now };
    let wants = OVERLAY_SIZES.lock().unwrap_or_else(|e| e.into_inner())[usize::from(full)].unwrap_or((now.w, now.h));
    let target = overlay_place::target(position, spot, screen, wants);
    #[cfg(target_os = "macos")]
    let real = overlay_macos::drawn_at(window);
    #[cfg(not(target_os = "macos"))]
    let real = None;

    let mut k = OVERLAY_KEEPER.lock().unwrap_or_else(|e| e.into_inner());
    let settled = k.asked.is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(200));
    let ask = k.keeper.next(target, now, real, settled);
    let new_screen = k.screen.replace(screen) != Some(screen);
    if new_screen || (ask.is_some() && settled && (2..=4).contains(&k.keeper.tries())) {
        log::info!("Overlay place: screen {screen:?}, scale {scale}, wanted {target:?}, window {now:?}, drawn {real:?}, asked {ask:?}, lag {lag}");
    }
    let Some(r) = ask else { return };
    k.asked = Some(std::time::Instant::now());
    drop(k);
    if (r.w - now.w).abs() > 0.5 || (r.h - now.h).abs() > 0.5 {
        if let Err(e) = window.set_size(tauri::LogicalSize::new(r.w, r.h)) {
            log::warn!("Failed to resize the overlay: {e}");
        }
    }
    if let Err(e) = window.set_position(tauri::LogicalPosition::new(r.x, r.y + lag)) {
        log::warn!("Failed to place the overlay: {e}");
    }
}

#[tauri::command]
async fn set_overlay_position(
    position: String,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if position != "off" && !config::OVERLAY_POSITIONS.contains(&position.as_str()) {
        return Err(format!("Invalid position: {}", position));
    }
    let mut s = state.lock().await;
    s.overlay_position = position;
    let _ = app_handle.emit("app-state-changed", s.clone());
    save_config(&app_handle, &s);
    // `overlay_loop` hides it when it is turned off.
    move_overlay(&app_handle, &s)
}

/// Whether the window holds the whole TAB overlay rather than the small box.
static OVERLAY_FULL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where the overlay window belongs for what it is showing.
fn overlay_spot<'a>(full: bool, overlay: &'a str, mini: &'a str) -> &'a str {
    match (full, overlay, mini) {
        (false, _, m) if m != "same" => m,
        (_, "off", _) => "top-left",
        (_, o, _) => o,
    }
}

fn move_overlay(app_handle: &tauri::AppHandle, s: &AppState) -> Result<(), String> {
    let Some(window) = app_handle.get_webview_window("overlay") else { return Ok(()) };
    let full = OVERLAY_FULL.load(std::sync::atomic::Ordering::Relaxed);
    let position = overlay_spot(full, &s.overlay_position, &s.mini_position).to_string();
    let spot = s.mini_spot;
    app_handle.run_on_main_thread(move || keep_overlay(&window, full, &position, spot))
        .map_err(|e| format!("Failed to place the overlay: {}", e))
}

/// Called by the overlay with the size of its content, so the window fits it:
/// nothing is cut off, and no empty window hangs below. `full` is which of the
/// two was measured, since the window may already be on its way to the other.
#[tauri::command]
async fn fit_overlay(
    height: f64,
    width: Option<f64>,
    full: bool,
    state: tauri::State<'_, SharedState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let size = (width.unwrap_or(OVERLAY_WIDTH), height);
    if !(size.0.is_finite() && size.1.is_finite() && size.0 >= 1.0 && size.1 >= 1.0) {
        return Ok(()); // nothing to show yet
    }
    OVERLAY_SIZES.lock().unwrap_or_else(|e| e.into_inner())[usize::from(full)] = Some(size);
    let s = state.lock().await;
    move_overlay(&app_handle, &s)
}

fn show_overlay(app_handle: &tauri::AppHandle, visible: bool) {
    let Some(window) = app_handle.get_webview_window("overlay") else { return };
    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = window.hwnd() {
        overlay_windows::set_visible(hwnd, visible);
    }
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        overlay_macos::set_visible(app_handle, visible);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = if visible { window.show() } else { window.hide() };
}

/// Whether the game is in front, so what stays on screen leaves with it.
/// True when that cannot be told.
async fn game_in_front() -> bool {
    #[cfg(target_os = "windows")]
    return overlay_windows::game_in_front();
    #[cfg(target_os = "macos")]
    {
        let ask = tokio::process::Command::new("sh")
            .args(["-c", "lsappinfo info -only name \"$(lsappinfo front)\""])
            .output();
        let Ok(Ok(out)) = tokio::time::timeout(std::time::Duration::from_secs(1), ask).await else { return true };
        let name = String::from_utf8_lossy(&out.stdout).to_lowercase();
        return !name.contains('=') || name.contains("league");
    }
    #[allow(unreachable_code)]
    true
}

/// What tells whether TAB is held. On macOS None without the Accessibility
/// permission; the first call then makes macOS ask for it.
fn keyboard() -> Option<device_query::DeviceState> {
    // `new` would panic without the permission, and that looks like a crash.
    match device_query::DeviceState::checked_new() {
        Some(ds) => {
            log::info!("Overlay keyboard listener active");
            Some(ds)
        }
        None => {
            log::warn!("TAB overlay disabled: no Accessibility permission");
            None
        }
    }
}

/// "Allow TAB" on the home screen (macOS). Clears what macOS has saved for the
/// app first: a permission given to an earlier build looks on in System Settings
/// but does nothing, and is not asked for again.
#[tauri::command]
async fn allow_overlay_keys(app_handle: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if !overlay_macos::keyboard_allowed() {
        let reset = tokio::process::Command::new("tccutil").args(["reset", "Accessibility", DATA_FOLDER]).output().await;
        log::info!("Accessibility reset: {:?}", reset.map(|o| o.status));
        let _ = keyboard(); // puts the app on the list again
    }
    open_access_settings("keys".to_string(), app_handle).await
}

/// Shows the overlay in game: all of it while TAB is held, otherwise only CS
/// and gold per minute (`live_stats`).
async fn overlay_loop(state: SharedState, app_handle: tauri::AppHandle) {
    use device_query::{DeviceQuery, Keycode};

    // What does not need the keyboard works without it.
    #[allow(unused_mut)]
    let mut device_state = keyboard();
    #[cfg(target_os = "macos")]
    let (mut asked, mut playing_now, mut shown_since, settled) =
        (None::<std::time::Instant>, false, None::<std::time::Instant>, Arc::new(std::sync::atomic::AtomicBool::new(false)));
    if let Some(window) = app_handle.get_webview_window("overlay") {
        let _ = window.set_ignore_cursor_events(true);
    }
    // What is on screen: nothing, or the overlay in full or not.
    let mut shown: Option<bool> = None;
    let mut told = std::time::Instant::now();
    let mut placed = std::time::Instant::now();
    let mut front = true;
    let mut front_checked: Option<std::time::Instant> = None;
    let front_every = std::time::Duration::from_millis(if cfg!(target_os = "macos") { 2000 } else { 250 });
    // Outside a game there is nothing to show and no key to wait for.
    let mut idle = false;

    loop {
        tokio::time::sleep(std::time::Duration::from_millis(if idle { 1000 } else { 50 })).await;

        // The permission can come and go while the app runs.
        #[cfg(target_os = "macos")]
        if asked.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2)) {
            asked = Some(std::time::Instant::now());
            let allowed = overlay_macos::keyboard_allowed();
            if !allowed {
                device_state = None;
            } else if device_state.is_none() {
                device_state = keyboard();
            }
            let recording = recorder::has_permission();
            let mut s = state.lock().await;
            if s.overlay_blocked == allowed || s.recording_permission != recording {
                s.overlay_blocked = !allowed;
                s.recording_permission = recording;
                let _ = app_handle.emit("app-state-changed", s.clone());
            }
        }

        // The TAB overlay and the small box are turned on and off apart.
        let (tabbed, stats) = {
            let s = state.lock().await;
            let in_game = s.status == ConnectionStatus::InGame;
            let playing = s.live_game.as_ref().is_some_and(|g| g.live_data.is_some());
            (in_game && s.overlay_position != "off", in_game && s.live_stats && playing)
        };
        let on = tabbed || stats;
        #[cfg(target_os = "macos")]
        if on != playing_now {
            playing_now = on;
            settled.store(false, std::sync::atomic::Ordering::Relaxed);
            overlay_macos::game(&app_handle, on);
        }
        if on && (stats || cfg!(target_os = "windows")) && front_checked.is_none_or(|t| t.elapsed() >= front_every) {
            front = game_in_front().await;
            front_checked = Some(std::time::Instant::now());
        }
        let tab = tabbed && device_state.as_ref().is_some_and(|d| d.get_keys().contains(&Keycode::Tab));
        let want = if !on {
            None
        } else if tab && (front || !cfg!(target_os = "windows")) {
            Some(true)
        } else if stats && front {
            Some(false)
        } else {
            None
        };

        // Tell the window which of the two to draw before it appears, and now
        // and then again in case it was not listening yet.
        if let Some(full) = want {
            if want != shown || told.elapsed() >= std::time::Duration::from_secs(1) {
                told = std::time::Instant::now();
                OVERLAY_FULL.store(full, std::sync::atomic::Ordering::Relaxed);
                let _ = app_handle.emit("overlay-full", full);
            }
        }
        // The screen can change under it (League's fullscreen does that) and a
        // resize can be lost, so it is put right all the time it is up.
        // Right after a screen change macOS moves it once more: look oftener.
        #[cfg(target_os = "macos")]
        let place_every = if overlay_macos::screen_lags() { 50 } else { 250 };
        #[cfg(not(target_os = "macos"))]
        let place_every = 250;
        if want.is_some() && (shown.is_none() || placed.elapsed() >= std::time::Duration::from_millis(place_every)) {
            placed = std::time::Instant::now();
            let s = state.lock().await;
            let _ = move_overlay(&app_handle, &s);
        }
        if want.is_some() != shown.is_some() {
            show_overlay(&app_handle, want.is_some());
        }
        shown = want;
        idle = !on;

        // Whether it can really be seen, checked when it has been up long
        // enough to be drawn, until it is or nothing is left to try.
        #[cfg(target_os = "macos")]
        if !settled.load(std::sync::atomic::Ordering::Relaxed) {
            shown_since = want.and(shown_since.or_else(|| Some(std::time::Instant::now())));
            if shown_since.is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(500)) {
                shown_since = None;
                overlay_macos::check(&app_handle, Arc::clone(&settled));
            }
        }
    }
}

/// The app's data folder, before Tauri is there to ask: %APPDATA%\app.fogchamp.desktop
/// on Windows. Must match `identifier` in tauri.conf.json.
const DATA_FOLDER: &str = "app.fogchamp.desktop";

fn data_dir() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
    };
    Some(base?.join(DATA_FOLDER))
}

/// Where release builds write their log. A release build has no console, so
/// without this every log line was lost.
fn log_dir() -> Option<std::path::PathBuf> {
    Some(data_dir()?.join("logs"))
}

/// Opens fogchamp.log for appending; past 5 MB it is moved to fogchamp.old.log.
fn log_file() -> Option<std::fs::File> {
    let dir = log_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("fogchamp.log");
    if std::fs::metadata(&path).map(|m| m.len() > 5_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("fogchamp.old.log"));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
}

/// Info and up from the app, warnings and up from libraries. `RUST_LOG`
/// still overrides it. Debug builds log to the console as before.
fn init_logging() {
    let env = env_logger::Env::default().default_filter_or("warn,fogchamp_lib=info");
    let mut builder = env_logger::Builder::from_env(env);
    if !cfg!(debug_assertions) {
        if let Some(file) = log_file() {
            builder.target(env_logger::Target::Pipe(Box::new(file)));
        }
    }
    builder.init();
}

/// A crash in the app's own code goes to the log: a release build has no console,
/// so it used to end a background loop without a trace.
fn log_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        log::error!("CRASH in {}: {info}\n{}", thread.name().unwrap_or("a thread"), std::backtrace::Backtrace::force_capture());
        before(info);
    }));
}

/// Waits before a crashed loop starts again: 3 s, doubling to a minute while
/// it keeps crashing.
fn restart_delay(crashes: u32) -> std::time::Duration {
    std::time::Duration::from_secs((3u64 << crashes.min(5)).min(60))
}

/// Runs a loop that should never end, and starts it again when it crashed.
/// Without this, the window stayed on whatever it showed until a restart.
async fn keep_running<F, Fut>(name: &'static str, delay: fn(u32) -> std::time::Duration, start: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    const LONG_RUN: std::time::Duration = std::time::Duration::from_secs(600);
    let mut crashes = 0;
    loop {
        let began = std::time::Instant::now();
        let Err(e) = tauri::async_runtime::spawn(start()).await else { return };
        if began.elapsed() >= LONG_RUN {
            crashes = 0;
        }
        let wait = delay(crashes);
        crashes += 1;
        log::error!("The {name} loop stopped ({e}); starting it again in {} s", wait.as_secs());
        tokio::time::sleep(wait).await;
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Before the log, which creates the new folder.
    let moved = data_dir().map(|d| migrate::from_querylol(&d));
    init_logging();
    log_panics();
    log::info!(
        "FogChamp {} (build {}, {})",
        env!("CARGO_PKG_VERSION"),
        option_env!("GITHUB_RUN_NUMBER").unwrap_or("local"),
        option_env!("GITHUB_SHA").map(|s| &s[..s.len().min(7)]).unwrap_or("-"),
    );

    if let Some(Some(result)) = moved {
        log::info!("Settings and recordings from QueryLoL: {result}");
    }

    let state: SharedState = Arc::new(Mutex::new(AppState::default()));

    let builder = tauri::Builder::default();
    // Must be the first plugin. A second start only brings this window to the
    // front: two copies spoke every cue twice, wrote runes and item sets twice
    // and fought over the same recording. macOS does this by itself.
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        log::info!("already running: showing the open window");
        tray::show_main(app);
    }));
    #[cfg(target_os = "windows")]
    let builder = builder.on_window_event(|window, event| {
        tray::on_window_event(window, event, |app| {
            // Say it once, ever: the app seems gone otherwise.
            if !config::load(app).tray_hint_shown {
                let _ = config::update(app, |cfg| cfg.tray_hint_shown = true);
                notify(app, "FogChamp is still running", "Click its icon near the clock to open it, or right-click to quit.");
            }
        });
    });
    #[cfg(target_os = "macos")]
    let builder = builder.on_window_event(tray::on_window_event);
    let builder = builder
        .manage(recorder::SharedRecorder::default())
        .plugin(tauri_plugin_opener::init());
    // macOS notifies through osascript (see `notify`); Windows uses the plugin.
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_auto_apply,
            set_region,
            apply_build_now,
            select_build_option,
            pick_champion,
            ban_champion,
            view_player_profile,
            view_match_details,
            back_to_lobby,
            swap_aram_bench,
            set_overlay_position,
            allow_overlay_keys,
            fit_overlay,
            set_overlay_style,
            set_team_items,
            write_pool_item_sets,
            set_tts_enabled,
            set_match_found_notify,
            set_close_to_tray,
            set_live_stats,
            set_mini_box,
            set_mini_spot,
            get_match_scoreboard,
            get_match_board,
            launch_league,
            set_flash_key,
            set_compare_rank,
            set_game_goal,
            speak,
            set_cue_volume,
            set_video_encoder,
            set_smaller_files,
            set_recordings_space,
            log_ui_error,
            hide_cursor,
            set_record_games,
            list_recordings,
            set_recording_kept,
            delete_recording,
            open_recordings_folder,
            log_playback,
            set_item_prices,
            get_item_texts,
            export_clip,
            reveal_clip,
            allow_screen_recording,
            open_access_settings,
            check_downloads,
            test_notification,
            restart_app,
            get_matchup_notes,
            set_matchup_note,
            get_matchup_record,
        ])
        .setup(|app| {
            // A crash or forced quit mid-game leaves a video with no metadata.
            let rec_dir = recorder::recordings_dir(app.handle());
            let (rec, handle) = (app.state::<recorder::SharedRecorder>().inner().clone(), app.handle().clone());
            std::thread::spawn(move || {
                recorder::recover_orphans(&rec_dir);
                recorder::make_all_plain(&rec_dir, &rec, || {
                    let _ = handle.emit("recordings-changed", ());
                });
            });
            recorder::prepare();
            // Load persisted preferences
            let cfg = config::load(app.handle());
            let (mini_scale, overlay_scale) = (cfg.mini_scale(), clamp_overlay_scale(cfg.overlay_scale()));
            let state = app.state::<SharedState>();
            {
                let mut s = tauri::async_runtime::block_on(state.lock());
                s.region = cfg.region;
                s.auto_apply = cfg.auto_apply;
                s.tts_enabled = cfg.tts_enabled;
                s.cue_volume = cfg.cue_volume;
                s.gpu_encoder_failed = cfg.gpu_encoder_failed;
                s.video_encoder = cfg.video_encoder;
                s.smaller_files = cfg.smaller_files;
                recorder::SMALLER_FILES.store(s.smaller_files, std::sync::atomic::Ordering::Relaxed);
                s.recordings_gb = cfg.recordings_gb;
                recorder::SPACE_GB.store(s.recordings_gb, std::sync::atomic::Ordering::Relaxed);
                s.record_games = cfg.record_games;
                s.match_found_notify = cfg.match_found_notify;
                s.close_to_tray = cfg.close_to_tray;
                s.live_stats = cfg.live_stats;
                s.mini_scale = mini_scale;
                s.mini_spot = cfg.mini_spot;
                s.mini_stats = cfg.mini_stats;
                s.mini_position = cfg.mini_position;
                s.overlay_position = cfg.overlay_position;
                #[cfg(target_os = "windows")]
                tray::set_keep(cfg.close_to_tray);
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                if let Err(e) = tray::create(app.handle()) {
                    log::warn!("tray: {e}");
                }
                s.recording_permission = recorder::has_permission();
                s.flash_key = cfg.flash_key;
                s.compare_rank = cfg.compare_rank;
                s.overlay_scale = overlay_scale;
                s.overlay_opacity = clamp_overlay_opacity(cfg.overlay_opacity);
                // Everything of an account waits for the client, unless the
                // last player is known; the watcher corrects it on login.
                if let Some(last) = config::load_last_player(app.handle()) {
                    let cfg = config::load(app.handle());
                    restore_player(&mut s, &cfg, last);
                }
            }

            // Spawn auto-reconnect watcher
            let state_clone = Arc::clone(&*app.state::<SharedState>());
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(keep_running("League", restart_delay, move || {
                watcher_loop(Arc::clone(&state_clone), app_handle.clone())
            }));

            // Spawn overlay keyboard listener (TAB hold-to-show)
            let overlay_state = Arc::clone(&*app.state::<SharedState>());
            let overlay_handle = app.handle().clone();
            tauri::async_runtime::spawn(keep_running("overlay", restart_delay, move || {
                overlay_loop(Arc::clone(&overlay_state), overlay_handle.clone())
            }));

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, _event| {
            // A click on the Dock icon, or the app opened again. Without this a
            // closed window could not be brought back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                tray::show_main(_app);
            }
        });
}

#[cfg(test)]
mod build_retry_tests {
    #[test]
    fn the_wait_doubles_up_to_half_a_minute() {
        let waits: Vec<u64> = (0..6).map(|n| super::build_retry_delay(n).as_secs()).collect();
        assert_eq!(waits, [3, 6, 12, 24, 30, 30]);
    }
}

#[cfg(test)]
mod crash_tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    #[test]
    fn a_crashed_loop_starts_again() {
        let runs = Arc::new(AtomicU32::new(0));
        let seen = Arc::clone(&runs);
        tauri::async_runtime::block_on(super::keep_running("test", |_| std::time::Duration::ZERO, move || {
            let run = seen.fetch_add(1, Ordering::SeqCst);
            async move { assert!(run >= 2, "crash on purpose") }
        }));
        assert_eq!(runs.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn it_waits_longer_while_it_keeps_crashing() {
        let waits: Vec<u64> = (0..6).map(|n| super::restart_delay(n).as_secs()).collect();
        assert_eq!(waits, [3, 6, 12, 24, 48, 60]);
    }
}

#[cfg(test)]
mod phase_tests {
    use super::{ConnectionStatus, StatsWait, DETAILS_AFTER, DETAILS_EVERY, DETAILS_TRIES};

    #[test]
    fn a_game_is_taken_in_whatever_is_on_screen() {
        let due = super::summary_due;
        // As it ends, and with an older match open or left while waiting.
        assert!(due(&ConnectionStatus::InGame, false, true));
        assert!(due(&ConnectionStatus::PostGame, false, true));
        assert!(due(&ConnectionStatus::Connected, true, true));
        // Once: not again on its own summary, nor after Back.
        assert!(!due(&ConnectionStatus::PostGame, false, false));
        assert!(!due(&ConnectionStatus::Connected, true, false));
        // The app was started on the client's post-game screen.
        assert!(due(&ConnectionStatus::Connected, false, false));
    }

    #[test]
    fn only_the_same_game_goes_on() {
        let live = |game_id: i64, allies: usize| -> crate::models::LiveGameState {
            serde_json::from_value(serde_json::json!({
                "game_id": game_id, "queue_name": "", "live_data": null, "recommended_build": null, "enemies": [],
                "allies": vec![crate::models::LiveGamePlayer::default(); allies],
            })).unwrap()
        };
        assert!(super::same_game(&live(7, 5), 7));
        assert!(!super::same_game(&live(7, 5), 8));
        // The client did not say which game, then or now.
        assert!(!super::same_game(&live(0, 5), 0));
        assert!(!super::same_game(&live(7, 5), 0));
        // Nothing worth keeping.
        assert!(!super::same_game(&live(7, 0), 7));
    }

    #[test]
    fn match_history_is_asked_only_after_the_client_had_its_time() {
        let mut w = StatsWait::new();
        let start = w.since;
        assert!(!w.details_due(start));
        assert!(w.details_due(start + DETAILS_AFTER));
        w.details_at = Some(start + DETAILS_AFTER);
        assert!(!w.details_due(start + DETAILS_AFTER + DETAILS_EVERY / 2));
        assert!(w.details_due(start + DETAILS_AFTER + DETAILS_EVERY));
        w.details_tries = DETAILS_TRIES;
        assert!(!w.details_due(start + DETAILS_AFTER + DETAILS_EVERY * 10));
    }

    #[test]
    fn a_finished_game_joins_the_recent_ones() {
        let list = |ids: &[i64]| -> Vec<crate::models::MatchHistoryEntry> {
            ids.iter().map(|id| serde_json::from_value(serde_json::json!({
                "game_id": id, "champion_id": 1, "queue_id": 420, "game_mode": "CLASSIC", "win": true, "kills": 1,
                "deaths": 1, "assists": 1, "duration_secs": 1800, "timestamp": 1, "cs": 1, "vision_score": 1,
                "gold_earned": 1, "total_damage": 1,
            })).unwrap()).collect()
        };
        let me = Some("me".to_string());
        let mut s = crate::AppState { summoner_puuid: me.clone(), match_history: list(&[1]), ..Default::default() };
        // Not listed yet: what is shown stays.
        assert!(!super::take_history(&mut s, &me, 2, list(&[1])));
        assert!(!super::take_history(&mut s, &me, 2, vec![]));
        assert!(super::in_history(&s.match_history, 1));
        // Another account has logged in meanwhile.
        assert!(!super::take_history(&mut s, &Some("other".into()), 2, list(&[2, 1])));
        assert!(super::take_history(&mut s, &me, 2, list(&[2, 1])));
        assert!(super::in_history(&s.match_history, 2));
        // It gives up at some point.
        let waits: u64 = (0..).map_while(super::history_delay).map(|d| d.as_secs()).sum();
        assert_eq!(waits, 360);
    }

    #[test]
    fn a_game_can_end_on_the_honor_screen() {
        // As in a client's log: Reconnect, WaitingForStats 0.1 s, PreEndOfGame 25 s, None.
        for p in ["WaitingForStats", "PreEndOfGame", "EndOfGame"] {
            assert!(super::after_game(p), "{p}");
        }
        for p in ["None", "Lobby", "ChampSelect", "InProgress", "Reconnect"] {
            assert!(!super::after_game(p), "{p}");
        }
    }
}

#[cfg(test)]
mod habit_tests {
    use super::*;

    fn stats(deaths: i64, unspent: usize) -> models::PostGameStats {
        let me = models::PostGamePlayer { champion_id: 86, is_local: true, deaths, ..Default::default() };
        let gold = models::Mistake { time: 600.0, kind: "unspent_gold".into(), ..Default::default() };
        models::PostGameStats {
            teams: vec![models::PostGameTeam { players: vec![me], ..Default::default() }],
            game_duration_secs: 1800, game_id: 7, mistakes: vec![gold; unspent], ..Default::default()
        }
    }

    #[test]
    fn unspent_gold_is_judged_only_when_the_game_was_followed() {
        let goal = config::GameGoal { metric: "unspent_gold".into(), target: 1.0 };
        assert!(evaluate_goal(&goal, &stats(5, 0), 420, false).is_none());
        assert!(evaluate_goal(&goal, &stats(5, 1), 420, true).unwrap().met);
        assert!(!evaluate_goal(&goal, &stats(5, 2), 420, true).unwrap().met);
    }

    #[test]
    fn a_game_is_remembered_once_and_old_ones_go() {
        let mut history = vec![];
        let game = game_mistakes(&stats(5, 2)).unwrap();
        assert_eq!(game.mistakes.len(), 2);
        remember_mistakes(&mut history, game.clone());
        remember_mistakes(&mut history, game.clone());
        assert_eq!(history.len(), 1);
        for id in 100..200 { remember_mistakes(&mut history, config::GameMistakes { game_id: id, ..game.clone() }); }
        assert_eq!((history.len(), history[0].game_id), (config::MISTAKE_HISTORY_MAX, 150));
    }

    #[test]
    fn the_last_player_comes_back_with_their_goal() {
        let mut cfg = config::UserConfig::default();
        cfg.set_goals("me", Some(config::GameGoal { metric: "deaths".into(), target: 5.0 }), vec![]);
        cfg.set_goals("other", None, vec![]);
        let mut s = AppState::default();
        restore_player(&mut s, &cfg, config::LastPlayer { puuid: "me".into(), name: Some("Me".into()), ranked: None, match_history: vec![] });
        assert_eq!((s.status == ConnectionStatus::Disconnected, s.summoner_name.as_deref()), (true, Some("Me")));
        assert_eq!(s.game_goal.unwrap().target, 5.0);
    }

    #[test]
    fn the_small_box_has_a_place_of_its_own() {
        assert_eq!(overlay_spot(false, "top-right", "same"), "top-right");
        assert_eq!(overlay_spot(false, "top-right", "bottom-left"), "bottom-left");
        assert_eq!(overlay_spot(true, "top-right", "bottom-left"), "top-right");
        assert_eq!(overlay_spot(false, "off", "same"), "top-left");
    }
}

#[cfg(test)]
mod lp_tests {
    use super::*;

    fn ranked(tier: &str, rank: &str, lp: i64) -> models::RankedInfo {
        models::RankedInfo { tier: tier.into(), rank: rank.into(), lp, wins: 0, losses: 0 }
    }

    #[test]
    fn a_reading_is_kept_only_when_the_rank_changed() {
        let mut h = vec![];
        assert!(!record_lp(&mut h, &ranked("NONE", "", 0), None));
        assert!(record_lp(&mut h, &ranked("SILVER", "III", 87), None));
        // The client still shows the old LP right after a game.
        assert!(!record_lp(&mut h, &ranked("SILVER", "III", 87), Some(7)));
        assert!(record_lp(&mut h, &ranked("SILVER", "II", 7), Some(7)));
        assert_eq!(h.iter().map(|e| e.game_id).collect::<Vec<_>>(), [None, Some(7)]);
        // Same LP in another division is a change.
        assert!(record_lp(&mut h, &ranked("SILVER", "I", 7), None));
        for i in 0..LP_HISTORY_MAX as i64 + 80 { record_lp(&mut h, &ranked("GOLD", "IV", i % 100), None); }
        assert_eq!((h.len(), h.last().unwrap().lp), (LP_HISTORY_MAX, 79));
    }

    #[test]
    fn older_readings_without_a_game_still_load() {
        let e: config::LpEntry = serde_json::from_str(r#"{"timestamp":1,"lp":5,"tier":"GOLD","rank":"II"}"#).unwrap();
        assert_eq!(e.game_id, None);
        assert!(!serde_json::to_string(&e).unwrap().contains("game_id"));
    }
}
