// The settings window: one section at a time, chosen on the left. Every row has
// its name and one line about it on the left and one control on the right.
//
// App.tsx and this file import from each other: use nothing from there while
// the module loads.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import { REGIONS, tierToCompare, titleCase, type AppState } from "./App";
import { MEASURED, TIERS } from "./benchmarks";
import { CheckIcon, GearIcon, Segmented, Select, Toggle } from "./ui";
import "./settings.css";

const OVERLAY_POSITIONS = [
  { value: "top-left", label: "Top left" }, { value: "top-right", label: "Top right" },
  { value: "bottom-left", label: "Bottom left" }, { value: "bottom-right", label: "Bottom right" },
  { value: "center", label: "Center" },
];

/** What the small in-game box can show: the player's own numbers only. */
export type MiniStat = "cs_min" | "gold_min" | "cs" | "kda" | "kp" | "vision" | "goal";
export const MINI_STATS: { key: MiniStat; label: string }[] = [
  { key: "cs_min", label: "CS/min" }, { key: "gold_min", label: "Gold/min" }, { key: "cs", label: "CS" },
  { key: "kda", label: "KDA" }, { key: "kp", label: "Kill participation" }, { key: "vision", label: "Vision score" },
  { key: "goal", label: "Your goal" },
];
const MINI_POSITIONS = [{ value: "same", label: "Same as the overlay" }, ...OVERLAY_POSITIONS, { value: "custom", label: "Your own spot…" }];

const percents = (...v: number[]) => v.map(n => ({ value: String(n), label: `${n}%` }));
const OVERLAY_SCALES = percents(80, 90, 100, 110, 120, 130, 150, 175, 200);
const MINI_SCALES = percents(75, 100, 125, 150, 175, 200, 225, 250);
const CUE_VOLUMES = percents(20, 40, 60, 80, 100);
const OVERLAY_OPACITIES = [{ value: "50", label: "See-through" }, { value: "70", label: "Light" }, { value: "90", label: "Dark" }, { value: "100", label: "Solid" }];
const VIDEO_ENCODERS = [{ value: "auto", label: "Automatic" }, { value: "gpu", label: "Graphics card" }, { value: "cpu", label: "Processor" }];

/** "build 23 · a1b2c3d · 2026-12-20" from GitHub Actions, "local build ·
 *  2026-12-20" otherwise: tells installed builds apart at a glance. */
const BUILD_LABEL = [
  __BUILD_INFO__.run ? `build ${__BUILD_INFO__.run}` : "local build",
  __BUILD_INFO__.sha,
  __BUILD_INFO__.date,
].filter(Boolean).join(" · ");

export const IS_MAC = navigator.userAgent.includes("Mac");
const IS_WINDOWS = navigator.userAgent.includes("Windows");

/** What macOS blocks of the things that are turned on. */
export function macBlocked(s: AppState): string[] {
  if (!IS_MAC) return [];
  return [
    s.overlay_blocked && s.overlay_position !== "off" ? "the TAB overlay" : "",
    s.recording_supported && s.record_games && !s.recording_permission ? "game recording" : "",
  ].filter(Boolean);
}

export type SettingsPage = "general" | "overlay" | "recording" | "access";
const PAGES: { key: SettingsPage; label: string; shown: (s: AppState) => boolean }[] = [
  { key: "general", label: "General", shown: () => true },
  { key: "overlay", label: "Overlay", shown: () => true },
  { key: "recording", label: "Recording", shown: s => s.recording_supported },
  { key: "access", label: "macOS access", shown: () => IS_MAC },
];

type Set = (cmd: string, args: Record<string, unknown>) => void;

function Row({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="set-row">
      <span className="q-toggle-text">
        <span className="q-toggle-label">{label}</span>
        {hint && <span className="q-toggle-hint">{hint}</span>}
      </span>
      <span className="set-control">{children}</span>
    </div>
  );
}

const Group = ({ title, children }: { title?: string; children: ReactNode }) => (
  <section className="set-group">
    {title && <h3>{title}</h3>}
    <div className="set-rows">{children}</div>
  </section>
);

function General({ state, set }: { state: AppState; set: Set }) {
  return (
    <>
      <Group>
        <Row label="Region" hint="For builds and counters from OP.GG">
          <Select label="Region" value={state.region} options={REGIONS} onChange={region => set("set_region", { region })} />
        </Row>
        <Row label="Compare me with" hint={`Averages measured ${MEASURED}`}>
          <Select label="Rank to compare with" value={state.compare_rank}
            options={[
              { value: "own", label: `My own rank (${titleCase(tierToCompare({ compare_rank: "own", ranked: state.ranked }))})` },
              ...TIERS.map(t => ({ value: t as string, label: titleCase(t) })),
            ]}
            onChange={rank => set("set_compare_rank", { rank })} />
        </Row>
        {IS_WINDOWS && (
          <Toggle label="Keep running in the tray" hint="When you close the window"
            checked={state.close_to_tray} onChange={() => set("set_close_to_tray", { enabled: !state.close_to_tray })} />
        )}
      </Group>
      <Group title="Champion select">
        <Toggle label="Apply the build for me" hint="Runes, spells and items when you lock in"
          checked={state.auto_apply} onChange={() => set("set_auto_apply", { enabled: !state.auto_apply })} />
        <Row label="Flash key" hint={state.flash_key === "off" ? "In the order OP.GG gives" : state.flash_key !== "auto" ? "Always on this key"
          : state.flash_key_detected ? `You use ${state.flash_key_detected} in your recent games` : "Found from your recent games"}>
          <Segmented label="Flash key" size="sm" value={state.flash_key} onChange={key => set("set_flash_key", { key })}
            options={[{ value: "auto", label: "Auto" }, { value: "D", label: "D" }, { value: "F", label: "F" }, { value: "off", label: "OP.GG" }]} />
        </Row>
      </Group>
      <Group title="Alerts">
        <Toggle label="Match found" hint="A notification while FogChamp is in the background"
          checked={state.match_found_notify} onChange={() => set("set_match_found_notify", { enabled: !state.match_found_notify })} />
        <Toggle label="Voice cues" hint="30 seconds before dragon, Baron, Herald and Voidgrubs"
          checked={state.tts_enabled} onChange={() => set("set_tts_enabled", { enabled: !state.tts_enabled })} />
        {state.tts_enabled && (
          <Row label="Volume">
            <button type="button" className="q-btn q-btn-secondary" onClick={() => set("speak", { text: "Drake spawning in 30 seconds", test: true })}>Test</button>
            <Select label="Voice cue volume" value={String(state.cue_volume)} options={CUE_VOLUMES} onChange={v => set("set_cue_volume", { volume: Number(v) })} />
          </Row>
        )}
      </Group>
    </>
  );
}

function Overlay({ state, set, onPlace }: { state: AppState; set: Set; onPlace: () => void }) {
  const on = state.overlay_position !== "off";
  // Where it goes when it is turned on again.
  const last = useRef("top-left");
  if (on) last.current = state.overlay_position;
  const setBox = (change: { stats?: MiniStat[]; position?: string; scale?: number }) =>
    set("set_mini_box", { stats: state.mini_stats, position: state.mini_position, scale: state.mini_scale, ...change });
  const [scale, opacity] = [state.overlay_scale ?? 1, state.overlay_opacity ?? 0.9];
  const background = (
    <Row label="Background" hint={on && state.live_stats ? "For the small stats box too" : undefined}>
      <Select label="Overlay background" value={String(Math.round(opacity * 100))} options={OVERLAY_OPACITIES}
        onChange={v => set("set_overlay_style", { scale, opacity: Number(v) / 100 })} />
    </Row>
  );
  return (
    <>
      <Group title="Hold TAB">
        <Toggle label="Show the overlay" hint="Your build, skill order, notes and objectives"
          checked={on} onChange={() => set("set_overlay_position", { position: on ? "off" : last.current })} />
        {on && <>
          <Row label="Position">
            <Select label="Overlay position" value={state.overlay_position} options={OVERLAY_POSITIONS}
              onChange={position => set("set_overlay_position", { position })} />
          </Row>
          <Row label="Size">
            <Select label="Overlay size" value={String(Math.round(scale * 100))} options={OVERLAY_SCALES}
              onChange={v => set("set_overlay_style", { scale: Number(v) / 100, opacity })} />
          </Row>
          {background}
        </>}
      </Group>
      <Group title="Always on screen">
        <Toggle label="Show the small stats box" hint="Your own numbers during the game"
          checked={state.live_stats} onChange={() => set("set_live_stats", { enabled: !state.live_stats })} />
        {state.live_stats && <>
          <div className="mini-picks" role="group" aria-label="What the small box shows">
            {MINI_STATS.map(m => {
              const picked = state.mini_stats.includes(m.key);
              return (
                <button key={m.key} type="button" className={`mini-pick ${picked ? "is-on" : ""}`} aria-pressed={picked}
                  onClick={() => {
                    const stats = picked ? state.mini_stats.filter(k => k !== m.key) : [...state.mini_stats, m.key];
                    if (stats.length > 0) setBox({ stats });
                  }}>{m.label}</button>
              );
            })}
          </div>
          <Row label="Position">
            {state.mini_position === "custom" && <button type="button" className="q-btn q-btn-secondary" onClick={onPlace}>Move it</button>}
            <Select label="Small box position" value={state.mini_position} options={MINI_POSITIONS}
              onChange={position => { if (position === "custom") onPlace(); else setBox({ position }); }} />
          </Row>
          <Row label="Size">
            <Select label="Small box size" value={String(Math.round(state.mini_scale * 100))} options={MINI_SCALES}
              onChange={v => setBox({ scale: Number(v) / 100 })} />
          </Row>
          {!on && background}
        </>}
      </Group>
    </>
  );
}

function Recording({ state, set }: { state: AppState; set: Set }) {
  const h264 = state.smaller_files === false;
  return (
    <Group>
      <Toggle label="Record games" hint={`Keeps the last 10, about ${IS_MAC && !h264 ? "1.1" : "1.6"} GB each`}
        checked={state.record_games} onChange={() => set("set_record_games", { enabled: !state.record_games })} />
      {state.record_games && (
        <Row label="Space for recordings" hint="The oldest go when it is full. Ones you keep don't count">
          <Select label="Space for recordings" value={String(state.recordings_gb ?? 15)}
            options={[5, 10, 15, 20, 0].map(gb => ({ value: String(gb), label: gb ? `${gb} GB` : "No limit" }))}
            onChange={v => set("set_recordings_space", { gb: Number(v) })} />
        </Row>
      )}
      {state.record_games && IS_MAC && (
        <Row label="Video format" hint={h264 ? "Bigger files that play almost everywhere" : "A third smaller. Clips may not play on older PCs"}>
          <Select label="Video format" value={h264 ? "h264" : "hevc"} options={[{ value: "hevc", label: "HEVC" }, { value: "h264", label: "H.264" }]}
            onChange={v => set("set_smaller_files", { enabled: v === "hevc" })} />
        </Row>
      )}
      {state.record_games && IS_WINDOWS && (
        <Row label="Record with" hint={
          state.video_encoder === "gpu" ? "1080p, 60 fps. Stops if the graphics card's encoder fails"
            : state.video_encoder === "cpu" ? "720p, 30 fps. Uses some of the processor while you play"
            : state.gpu_encoder_failed ? "The graphics card failed, so the processor is used (720p, 30 fps). Pick Automatic again to retry"
            : "The graphics card (1080p, 60 fps), or the processor if it fails"}>
          <Select label="Video encoder" value={state.video_encoder} options={VIDEO_ENCODERS} onChange={encoder => set("set_video_encoder", { encoder })} />
        </Row>
      )}
    </Group>
  );
}

/** Whether Downloads was found open with this version. Looking makes macOS ask,
 *  so it is only looked up when the player presses the button. */
const DOWNLOADS_KEY = "fogchamp.downloads";
const savedDownloads = () => { try { return localStorage.getItem(DOWNLOADS_KEY) === __BUILD_INFO__.version; } catch { return false; } };

/** Every access the app needs from macOS, each with its state and a button. */
function MacAccess({ state, onError }: { state: AppState; onError: (e: string) => void }) {
  const [keysAsked, setKeysAsked] = useState(false);
  const [notified, setNotified] = useState(false);
  const [downloads, setDownloads] = useState<"ok" | "blocked" | "unknown">(() => savedDownloads() ? "ok" : "unknown");
  const run = (cmd: string, args?: Record<string, unknown>) => { invoke(cmd, args).catch(e => onError(String(e))); };
  const checkDownloads = () => {
    invoke<boolean>("check_downloads").then(ok => {
      setDownloads(ok ? "ok" : "blocked");
      try { if (ok) localStorage.setItem(DOWNLOADS_KEY, __BUILD_INFO__.version); else localStorage.removeItem(DOWNLOADS_KEY); } catch { /* only not remembered */ }
    }).catch(e => onError(String(e)));
  };
  // Back from System Settings: look again. macOS asks only once.
  useEffect(() => {
    if (downloads !== "blocked") return;
    window.addEventListener("focus", checkDownloads);
    return () => window.removeEventListener("focus", checkDownloads);
  }, [downloads]); // eslint-disable-line
  const restart = !state.recording_permission && state.recording_asked;
  const row = (name: string, why: string, ok: boolean, buttons: ReactNode) => (
    <Row label={name} hint={why}>{ok ? <span className="set-ok"><CheckIcon /> Allowed</span> : buttons}</Row>
  );
  const button = (label: string, onClick: () => void, primary = false) => (
    <button type="button" className={`q-btn ${primary ? "q-btn-primary" : "q-btn-secondary"}`} onClick={onClick}>{label}</button>
  );
  return (
    <Group>
      {row("Accessibility", keysAsked && state.overlay_blocked ? "Turn on FogChamp in the list that opened" : "To see that you hold TAB, for the overlay", !state.overlay_blocked,
        button(keysAsked ? "Open again" : "Allow", () => { setKeysAsked(true); run("allow_overlay_keys"); }, true))}
      {state.recording_supported && row("Screen Recording", restart ? "Turn on FogChamp in the list, then restart it" : "To record your games", state.recording_permission,
        restart ? <>{button("Open list", () => run("allow_screen_recording"))}{button("Restart", () => run("restart_app"), true)}</>
          : button("Allow", () => run("allow_screen_recording"), true))}
      {state.recording_supported && row("Downloads folder", downloads === "blocked" ? "Turn on Downloads under FogChamp" : "To save the clips you cut", downloads === "ok",
        downloads === "blocked" ? button("Open list", () => run("open_access_settings", { page: "downloads" }), true) : button("Allow", checkDownloads))}
      {row("Notifications", notified ? "Nothing came? Turn on Script Editor in the list" : "For match found. macOS doesn't say if they are on", false, <>
        {notified && button("Open list", () => run("open_access_settings", { page: "notifications" }))}
        {button("Test", () => { setNotified(true); run("test_notification"); })}
      </>)}
    </Group>
  );
}

/** The gear and its window. `page`: the open section, or null when closed. */
export function Settings({ state, page, setPage, onError, onPlace }: {
  state: AppState; page: SettingsPage | null; setPage: (p: SettingsPage | null) => void;
  onError: (e: string) => void; onPlace: () => void;
}) {
  const last = useRef<SettingsPage>("general");
  if (page) last.current = page;
  const gear = useRef<HTMLButtonElement>(null);
  const blocked = macBlocked(state).length;
  return (
    <>
      <button ref={gear} type="button" className={`q-btn q-btn-secondary q-btn-icon ${page ? "is-on" : ""}`}
        aria-label="Settings" aria-haspopup="dialog" aria-expanded={!!page} onClick={() => setPage(blocked ? "access" : last.current)}>
        <GearIcon />
      </button>
      {page && createPortal(
        <Window state={state} page={page} setPage={setPage} blocked={blocked} onError={onError} onPlace={onPlace}
          onClose={() => { setPage(null); gear.current?.focus(); }} />, document.body)}
    </>
  );
}

function Window({ state, page, setPage, blocked, onError, onPlace, onClose }: {
  state: AppState; page: SettingsPage; setPage: (p: SettingsPage) => void; blocked: number;
  onError: (e: string) => void; onPlace: () => void; onClose: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const set: Set = (cmd, args) => { invoke(cmd, args).catch(() => {}); };
  const pages = PAGES.filter(p => p.shown(state));
  const current = pages.find(p => p.key === page) ?? pages[0];
  useEffect(() => { box.current?.querySelector<HTMLElement>("[aria-current=page]")?.focus(); }, []);
  const keys = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      // An open list closes first, by itself.
      if (!box.current?.querySelector("[aria-haspopup=listbox][aria-expanded=true]")) onClose();
    } else if (e.key === "Tab") {
      const all = [...box.current!.querySelectorAll<HTMLElement>("button, input")];
      const [first, end] = [all[0], all[all.length - 1]];
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); end.focus(); }
      else if (!e.shiftKey && document.activeElement === end) { e.preventDefault(); first.focus(); }
    }
  };
  return (
    <div className="set-back" onMouseDown={e => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="set-window" role="dialog" aria-modal="true" aria-label="Settings" tabIndex={-1} ref={box} onKeyDown={keys}>
        <nav className="set-nav" aria-label="Settings">
          <h2>Settings</h2>
          {pages.map(p => (
            <button key={p.key} type="button" aria-current={p === current ? "page" : undefined} onClick={() => setPage(p.key)}>
              {p.label}
              {p.key === "access" && blocked > 0 && <span className="set-count" title={`${blocked} blocked`}>{blocked}</span>}
            </button>
          ))}
          <p title={`${BUILD_LABEL}. The build number is the GitHub Actions run that built it.`}>FogChamp {__BUILD_INFO__.version}<br />{BUILD_LABEL}</p>
        </nav>
        <div className="set-page">
          <header>
            <h2>{current.label}</h2>
            <button type="button" className="set-close" aria-label="Close settings" onClick={onClose}>
              <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" /></svg>
            </button>
          </header>
          <div className="set-body" key={current.key}>
            {current.key === "general" && <General state={state} set={set} />}
            {current.key === "overlay" && <Overlay state={state} set={set} onPlace={onPlace} />}
            {current.key === "recording" && <Recording state={state} set={set} />}
            {current.key === "access" && <MacAccess state={state} onError={onError} />}
          </div>
        </div>
      </div>
    </div>
  );
}
