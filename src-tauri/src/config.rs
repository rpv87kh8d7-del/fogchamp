use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Persistent app config. Schema v2 keeps shared toggles at the top and
/// per-account state (LP history) under `accounts`, keyed by Riot puuid so
/// switching accounts in the LoL client doesn't mix LP charts / daily stats.
///
/// `legacy_lp_history` is a migration-only field: deserialised from a v1
/// config that lacked the `accounts` map. The first time we know the active
/// puuid we move that history into the corresponding bucket and stop writing
/// the legacy key.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserConfig {
    #[serde(default = "default_region")]
    pub region: String,
    #[serde(default = "default_true")]
    pub auto_apply: bool,
    #[serde(default)]
    pub tts_enabled: bool,
    /// How loud the voice cues are (0-100).
    #[serde(default = "default_volume")]
    pub cue_volume: u8,
    #[serde(default)]
    pub record_games: bool,
    /// "auto" | "gpu" | "cpu": what encodes recordings.
    #[serde(default = "default_flash_key")]
    pub video_encoder: String,
    /// Recordings in HEVC on a Mac: a third smaller than H.264.
    #[serde(default = "default_true")]
    pub smaller_files: bool,
    /// Room for recordings in GB, 0 for no limit: `recorder::SPACE_CHOICES`.
    #[serde(default = "default_recordings_gb")]
    pub recordings_gb: u32,
    /// The graphics card's encoder has failed here: "auto" uses the processor.
    #[serde(default)]
    pub gpu_encoder_failed: bool,
    #[serde(default = "default_true")]
    pub match_found_notify: bool,
    /// Closing the window keeps the app in the tray (Windows).
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    /// CS and gold per minute stay on screen during the game.
    #[serde(default = "default_true")]
    pub live_stats: bool,
    /// What that small box shows (`MINI_STATS`), and where: an overlay
    /// position, "same" as the TAB overlay, or "custom" for `mini_spot`.
    #[serde(default = "default_mini_stats")]
    pub mini_stats: Vec<String>,
    #[serde(default = "default_mini_position")]
    pub mini_position: String,
    /// Its size. None until the player picks one: `UserConfig::mini_scale`.
    #[serde(default)]
    pub mini_scale: Option<f64>,
    /// The player's own spot, as a share (0-1) of the room the box has on the
    /// screen, from the left and from the top.
    #[serde(default = "default_mini_spot")]
    pub mini_spot: [f64; 2],
    #[serde(default = "default_overlay_position")]
    pub overlay_position: String,
    /// The player has been told so once.
    #[serde(default)]
    pub tray_hint_shown: bool,
    #[serde(default = "default_flash_key")]
    pub flash_key: String,
    /// Whose averages the player is compared with: "own" or a tier.
    #[serde(default = "default_compare_rank")]
    pub compare_rank: String,
    #[serde(default = "default_overlay_scale")]
    pub overlay_scale: f64,
    /// Whether that size is from 0.29.8 or later: `UserConfig::overlay_scale`.
    #[serde(default)]
    pub overlay_sized: bool,
    #[serde(default = "default_overlay_opacity")]
    pub overlay_opacity: f64,

    #[serde(default)]
    pub accounts: HashMap<String, AccountState>,

    /// Player-written matchup notes keyed "{myChampionId}:{enemyChampionId}".
    /// Shared across accounts: they describe a matchup, not an account.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub matchup_notes: HashMap<String, String>,

    /// Migration-only: present on configs written by versions ≤ 0.14.x.
    /// Read on load, then folded into `accounts[active_puuid]` on first save
    /// and dropped from disk going forward.
    #[serde(default, rename = "lp_history", skip_serializing_if = "Vec::is_empty")]
    pub legacy_lp_history: Vec<LpEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AccountState {
    #[serde(default)]
    pub lp_history: Vec<LpEntry>,
    /// The one goal the player is working on (None = no goal).
    #[serde(default)]
    pub goal: Option<GameGoal>,
    /// How each game went against the goal active at the time, oldest first,
    /// capped at `GOAL_HISTORY_MAX`.
    #[serde(default)]
    pub goal_history: Vec<GoalOutcome>,
    /// Mistakes in each game followed from start to end, clean games
    /// included, oldest first, capped at `MISTAKE_HISTORY_MAX`. Kept apart
    /// from recordings, which come and go.
    #[serde(default)]
    pub mistake_history: Vec<GameMistakes>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GameMistakes {
    pub game_id: i64,
    /// Epoch ms at the end of the game.
    pub timestamp: i64,
    pub champion_id: i64,
    pub mistakes: Vec<MistakeMark>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MistakeMark {
    pub kind: String,
    pub time: f64,
}

/// Per-game goal. `metric` is one of `GOAL_METRICS`; deaths and unspent_gold
/// (deaths with a lot of gold in hand) are "at most", the others "at least". Percent metrics (kp, damage_share) are
/// stored as 0-100, not fractions, so the target reads as typed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameGoal {
    pub metric: String,
    pub target: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoalOutcome {
    pub game_id: i64,
    /// Epoch ms when the game was evaluated (the end of the game).
    pub timestamp: i64,
    pub metric: String,
    pub target: f64,
    /// Rounded to the precision the UI shows, so "7.0 vs 7.0" never reads as a miss.
    pub value: f64,
    pub met: bool,
    #[serde(default)]
    pub champion_id: i64,
    #[serde(default)]
    pub queue_id: i64,
}

pub const GOAL_METRICS: [&str; 6] = ["deaths", "unspent_gold", "cs_min", "vision_min", "kp", "damage_share"];
pub const TIERS: [&str; 10] = ["IRON", "BRONZE", "SILVER", "GOLD", "PLATINUM", "EMERALD", "DIAMOND", "MASTER", "GRANDMASTER", "CHALLENGER"];
pub const GOAL_HISTORY_MAX: usize = 100;
pub const MISTAKE_HISTORY_MAX: usize = 50;
/// The player's own numbers the small in-game box can show.
pub const MINI_STATS: [&str; 7] = ["cs_min", "gold_min", "cs", "kda", "kp", "vision", "goal"];
pub const OVERLAY_POSITIONS: [&str; 5] = ["top-left", "top-right", "bottom-left", "bottom-right", "center"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LpEntry {
    pub timestamp: i64,
    pub lp: i64,
    pub tier: String,
    pub rank: String,
    /// The ranked game it was read right after, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<i64>,
}

fn default_region() -> String { "euw".to_string() }
fn default_true() -> bool { true }
fn default_flash_key() -> String { "auto".to_string() }
fn default_recordings_gb() -> u32 { crate::recorder::DEFAULT_SPACE_GB }
fn default_volume() -> u8 { 100 }
fn default_compare_rank() -> String { "own".to_string() }
fn default_mini_stats() -> Vec<String> { vec!["cs_min".into(), "gold_min".into()] }
/// Bottom right, above the teammates' icons (`TEAM_SPOT` in BoxPlacer.tsx).
pub fn default_mini_spot() -> [f64; 2] { [1.0, 0.65] }
/// The sizes of the small box, in steps of a quarter.
pub fn clamp_mini_scale(v: f64) -> f64 {
    if v.is_finite() { ((v * 4.0).round() / 4.0).clamp(0.75, 2.5) } else { 1.0 }
}

impl UserConfig {
    /// On a Mac the overlay was too small to read at the size it always had, so
    /// that size becomes a larger one, once.
    pub fn overlay_scale(&self) -> f64 {
        if cfg!(target_os = "macos") && !self.overlay_sized && self.overlay_scale == 1.0 { 1.5 } else { self.overlay_scale }
    }

    /// The small box followed the overlay's size before it had its own. On a
    /// Mac that was far too small to read during a game.
    pub fn mini_scale(&self) -> f64 {
        let mac = if cfg!(target_os = "macos") { 1.75 } else { 1.0 };
        clamp_mini_scale(self.mini_scale.unwrap_or(self.overlay_scale * mac))
    }
}

fn default_mini_position() -> String { "same".to_string() }
fn default_overlay_position() -> String { "top-left".to_string() }
fn default_overlay_scale() -> f64 { 1.0 }
fn default_overlay_opacity() -> f64 { 0.9 }

impl UserConfig {
    /// Returns the LP history for a given puuid (empty if unknown).
    /// If the legacy field is populated and `accounts` doesn't yet have a
    /// bucket for this puuid, that legacy data is treated as belonging to it
    /// (the only account this user has ever played from this install).
    pub fn lp_history_for(&self, puuid: &str) -> Vec<LpEntry> {
        if let Some(acc) = self.accounts.get(puuid) {
            return acc.lp_history.clone();
        }
        if !self.legacy_lp_history.is_empty() {
            return self.legacy_lp_history.clone();
        }
        vec![]
    }

    /// Active goal and goal outcomes for a puuid.
    pub fn goals_for(&self, puuid: &str) -> (Option<GameGoal>, Vec<GoalOutcome>) {
        self.accounts.get(puuid)
            .map(|acc| (acc.goal.clone(), acc.goal_history.clone()))
            .unwrap_or_default()
    }

    pub fn set_goals(&mut self, puuid: &str, goal: Option<GameGoal>, history: Vec<GoalOutcome>) {
        let acc = self.accounts.entry(puuid.to_string()).or_default();
        acc.goal = goal;
        acc.goal_history = history;
    }

    pub fn mistakes_for(&self, puuid: &str) -> Vec<GameMistakes> {
        self.accounts.get(puuid).map(|acc| acc.mistake_history.clone()).unwrap_or_default()
    }

    pub fn set_mistakes(&mut self, puuid: &str, history: Vec<GameMistakes>) {
        self.accounts.entry(puuid.to_string()).or_default().mistake_history = history;
    }

    /// Stores LP history for a puuid and clears the migration field.
    pub fn set_lp_history(&mut self, puuid: &str, history: Vec<LpEntry>) {
        self.accounts.entry(puuid.to_string()).or_default().lp_history = history;
        self.legacy_lp_history.clear();
    }
}

/// The account last seen, so the home screen has something to show before the
/// League client runs. Its goals and LP history are in `accounts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastPlayer {
    pub puuid: String,
    pub name: Option<String>,
    pub ranked: Option<crate::models::RankedInfo>,
    pub match_history: Vec<crate::models::MatchHistoryEntry>,
}

fn last_player_path(app_handle: &tauri::AppHandle) -> Result<PathBuf, String> {
    config_path(app_handle).map(|p| p.with_file_name("last_player.json"))
}

pub fn load_last_player(app_handle: &tauri::AppHandle) -> Option<LastPlayer> {
    let text = std::fs::read_to_string(last_player_path(app_handle).ok()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_last_player(app_handle: &tauri::AppHandle, player: &LastPlayer) {
    let write = || -> Result<(), String> {
        let text = serde_json::to_string(player).map_err(|e| e.to_string())?;
        write_whole(&last_player_path(app_handle)?, &text)
    };
    if let Err(e) = write() { log::warn!("Could not save the last player: {}", e); }
}

/// A file of its own next to config.json.
pub fn data_file(app_handle: &tauri::AppHandle, name: &str) -> Result<PathBuf, String> {
    config_path(app_handle).map(|p| p.with_file_name(name))
}

fn config_path(app_handle: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    let dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data dir: {}", e))?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create app data dir: {}", e))?;
    Ok(dir.join("config.json"))
}

/// Reading and saving the config is one step at a time: two saves at once would
/// each write back what the other had just changed.
static CONFIG_FILE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load(app_handle: &tauri::AppHandle) -> UserConfig {
    let _one = CONFIG_FILE.lock().unwrap_or_else(|e| e.into_inner());
    config_path(app_handle).and_then(|p| read_config(&p)).unwrap_or_else(|e| {
        log::error!("Could not read the settings: {e}");
        fresh()
    })
}

/// Changes the saved config. Nothing is written when the file is there but
/// cannot be read now: that would replace everything in it with defaults.
pub fn update(app_handle: &tauri::AppHandle, change: impl FnOnce(&mut UserConfig)) -> Result<UserConfig, String> {
    let _one = CONFIG_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let result = config_path(app_handle).and_then(|p| update_file(&p, change));
    if let Err(e) = &result {
        log::error!("Could not save the settings: {e}");
    }
    result
}

/// Not the derived Default: it ignores the serde defaults, so a fresh install
/// got region "" and every default-on toggle off. An empty object applies them.
fn fresh() -> UserConfig {
    serde_json::from_str("{}").expect("all config fields have serde defaults")
}

fn backup_of(path: &Path) -> PathBuf {
    path.with_extension("backup.json")
}

fn update_file(path: &Path, change: impl FnOnce(&mut UserConfig)) -> Result<UserConfig, String> {
    let mut config = read_config(path)?;
    change(&mut config);
    let text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    // What is there was just read without trouble, so it is a good backup.
    if path.exists() {
        if let Err(e) = std::fs::copy(path, backup_of(path)) {
            log::warn!("No backup of the settings: {e}");
        }
    }
    write_whole(path, &text)?;
    Ok(config)
}

/// The config on disk; defaults when there is none yet. A damaged one is put
/// aside, never overwritten, and the backup from the save before takes over.
fn read_config(path: &Path) -> Result<UserConfig, String> {
    let mut tries = 0;
    let bytes = loop {
        match std::fs::read(path) {
            Ok(bytes) => break bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(fresh()),
            // Another program can hold it for a moment (a virus scanner).
            Err(_) if tries < 3 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let damage = match serde_json::from_slice(&bytes) {
        Ok(config) => return Ok(config),
        Err(e) => e,
    };
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let aside = path.with_extension(format!("damaged-{stamp}.json"));
    std::fs::rename(path, &aside).map_err(|e| format!("damaged ({damage}) and could not be put aside: {e}"))?;
    log::error!("The settings were damaged ({damage}); kept as {}", aside.display());
    let Some(saved) = std::fs::read(backup_of(path)).ok().and_then(|b| serde_json::from_slice::<UserConfig>(&b).ok()) else {
        log::error!("There is no backup of the settings: starting with the defaults");
        return Ok(fresh());
    };
    std::fs::copy(backup_of(path), path).map_err(|e| e.to_string())?;
    log::warn!("The settings are back from the backup");
    Ok(saved)
}

/// Writes a file so that it is always whole: beside it first, then in its
/// place. A crash, a full disk or a power cut leaves the old one.
pub fn write_whole(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let part = path.with_extension("part");
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&part, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        e.to_string()
    })
}

#[cfg(test)]
mod file_tests {
    use super::*;

    /// A folder of its own for each test.
    fn config_in(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fogchamp-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("config.json")
    }
    fn files(path: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(path.parent().unwrap()).unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
    fn note(path: &Path, text: &str) {
        update_file(path, |c| { c.matchup_notes.insert("1:2".into(), text.into()); }).unwrap();
    }

    #[test]
    fn a_first_start_gets_the_defaults() {
        let path = config_in("first");
        let c = read_config(&path).unwrap();
        assert!(c.auto_apply && !c.region.is_empty());
        assert!(files(&path).is_empty());
    }

    #[test]
    fn a_damaged_file_is_kept_and_the_backup_used() {
        let path = config_in("damaged");
        note(&path, "first");
        note(&path, "second");
        // Cut off half way, as the old way of saving could leave it.
        let whole = std::fs::read(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        assert_eq!(read_config(&path).unwrap().matchup_notes["1:2"], "first");
        // It is in place again, and what was damaged can still be looked at.
        assert_eq!(read_config(&path).unwrap().matchup_notes["1:2"], "first");
        assert!(files(&path).iter().any(|f| f.starts_with("config.damaged-")));
        // The next change keeps the rest.
        update_file(&path, |c| c.region = "kr".into()).unwrap();
        assert_eq!(read_config(&path).unwrap().matchup_notes["1:2"], "first");
    }

    #[test]
    fn damaged_without_a_backup_is_still_not_lost() {
        let path = config_in("no-backup");
        for broken in ["", "{\"region\": \"eu"] {
            std::fs::write(&path, broken).unwrap();
            assert!(read_config(&path).unwrap().matchup_notes.is_empty());
            assert!(!path.exists());
        }
        assert!(files(&path).iter().any(|f| f.starts_with("config.damaged-")));
    }

    #[test]
    fn one_that_cannot_be_read_is_not_replaced() {
        let path = config_in("unreadable");
        // A folder in its place: there, but no file to read.
        std::fs::create_dir(&path).unwrap();
        assert!(update_file(&path, |c| c.region = "kr".into()).is_err());
        assert!(path.is_dir());
    }

    #[test]
    fn a_failed_write_leaves_the_old_file() {
        let path = config_in("full");
        write_whole(&path, "old").unwrap();
        // Nothing can be written beside it.
        std::fs::create_dir(path.with_extension("part")).unwrap();
        assert!(write_whole(&path, "new").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    }
}
