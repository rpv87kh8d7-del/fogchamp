// Game recordings: the post-game card, the review player and the library.
// The backend (recorder.rs) writes `{id}.mp4` plus `{id}.json` with the key
// moments, the gold timeline and the offset that maps game time to video
// time (`video_t = game_t + offset_secs`).
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { reviewItems, reviewSecs, type ReviewItem, type ReviewShow } from "./habits";
import { bestPlays, type GoodPlay } from "./goodPlays";
import { Segmented } from "./ui";
import "./recordings.css";

export interface KeyMoment {
  time: number;
  kind: string; // kill | death | assist | multikill | objective | end
  title: string;
  detail: string;
  ally: boolean;
  /** "solo" for a kill without assists, "steal" for an objective you stole;
   *  not in recordings made before 0.29.11. */
  tag?: string;
}

/** A mistake detected in your own game (mistakes.rs). */
export interface Mistake {
  time: number;
  kind: string; // unspent_gold | early_death | quick_death | cs_gap | no_vision
  title: string;
  detail: string;
  takeaway: string;
  severity: number;
}

export interface Recording {
  id: string;
  path: string;
  created_at: number;
  duration_secs: number;
  bytes: number;
  offset_secs: number | null;
  kept: boolean;
  interrupted: boolean;
  game_id: number;
  champion_id: number;
  queue: string;
  win: boolean | null;
  kills: number;
  deaths: number;
  assists: number;
  moments: KeyMoment[];
  gold_timeline: { game_time: number; gold_diff: number }[];
  /** Empty in recordings made before mistake detection existed. */
  mistakes?: Mistake[];
}

export type ChampionMap = Record<string, { key: string; name: string }>;

export interface RecordingStatus {
  active: boolean;
  error: string | null;
}

/** Seconds of lead-in before a moment, so a jump shows how it started. */
const LEAD = 8;
/** Mirrors KEEP_RECENT in recorder.rs. */
const KEEP_RECENT = 10;
/** How long a deleted recording can still be restored. */
const UNDO_MS = 6000;

export function useRecordings(): Recording[] {
  const [list, setList] = useState<Recording[]>([]);
  useEffect(() => {
    const load = () => invoke<Recording[]>("list_recordings").then(setList).catch(() => {});
    load();
    const unlisten = listen("recordings-changed", load);
    return () => { unlisten.then(fn => fn()); };
  }, []);
  return list;
}

// ---------- helpers ----------

const offsetOf = (r: Recording) => r.offset_secs ?? 0;
const toVideo = (r: Recording, gameT: number) => Math.max(0, gameT + offsetOf(r));
const gameLength = (r: Recording) => Math.max(0, r.duration_secs - offsetOf(r));
/** The size is in the address so a file rewritten in place is loaded afresh. */
export const videoUrl = (r: Recording) => `${convertFileSrc(r.path)}?v=${r.bytes}`;

export function fmtClock(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

function fmtSize(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(bytes / 1e6))} MB`;
}

function fmtWhen(unix: number): string {
  const d = new Date(unix * 1000);
  const now = new Date();
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const days = Math.round((new Date(now.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / 86400000);
  if (days === 0) return `Today ${time}`;
  if (days === 1) return `Yesterday ${time}`;
  if (days < 7) return `${d.toLocaleDateString([], { weekday: "short" })} ${time}`;
  return `${d.toLocaleDateString([], { day: "numeric", month: "short" })} ${time}`;
}

const MULTI_RANK: Record<string, number> = { "Penta kill": 5, "Quadra kill": 4, "Triple kill": 3, "Double kill": 2 };

/** The moment a recording is best opened at: the biggest multikill, else a
 *  kill, else an objective your team took. */
function bestMoment(r: Recording): KeyMoment | null {
  const multis = r.moments.filter(m => m.kind === "multikill")
    .sort((a, b) => (MULTI_RANK[b.title] ?? 0) - (MULTI_RANK[a.title] ?? 0));
  return multis[0]
    ?? r.moments.find(m => m.kind === "kill")
    ?? r.moments.find(m => m.kind === "objective" && m.ally && m.title === "Baron")
    ?? r.moments.find(m => m.kind === "objective" && m.ally)
    ?? null;
}

type Bucket = "kill" | "death" | "obj" | "mistake";
const bucketOf = (m: KeyMoment): Bucket | null =>
  m.kind === "kill" || m.kind === "multikill" || m.kind === "assist" ? "kill"
    : m.kind === "death" ? "death"
    : m.kind === "objective" ? "obj"
    : m.kind === "mistake" ? "mistake" : null;

/** Key moments plus detected mistakes, in game order, for the player. */
const withMistakes = (r: Recording): KeyMoment[] =>
  [...r.moments, ...(r.mistakes ?? []).map(m => ({ time: m.time, kind: "mistake", title: m.title, detail: m.detail, ally: false }))]
    .sort((a, b) => a.time - b.time);

/** CSS class giving a moment its marker shape and colour. */
const markClass = (m: KeyMoment) =>
  m.kind === "death" ? "rec-mk-death"
    : m.kind === "mistake" ? "rec-mk-mistake"
    : m.kind === "assist" ? "rec-mk-assist"
    : m.kind === "objective" ? (m.ally ? "rec-mk-obj" : "rec-mk-obj-enemy")
    : "rec-mk-kill";

/** Star for a good play, triangle for a death or mistake, both for a stretch
 *  that holds both. */
const ToneMark = ({ item }: { item: ReviewItem }) => (
  <span className="rec-tone">
    {item.tone !== "bad" && <span className="rec-mk rec-mk-good" role="img" aria-label="Good play" />}
    {item.tone !== "good" && <span className="rec-mk rec-mk-mistake" role="img" aria-label="Death or mistake" />}
  </span>
);

const resultLabel = (r: Recording) =>
  r.win === true ? "Victory" : r.win === false ? "Defeat" : r.interrupted ? "Interrupted" : "Practice";
const resultClass = (r: Recording) => r.win === true ? "rec-win" : r.win === false ? "rec-loss" : "rec-neutral";

function Icon({ name, size = 16 }: { name: "play" | "pause" | "keep" | "kept" | "trash" | "prev" | "next" | "folder" | "close" | "clip" | "warn" | "full" | "unfull" | "list" | "sound" | "muted"; size?: number }) {
  const p = { width: size, height: size, viewBox: "0 0 24 24", "aria-hidden": true } as const;
  switch (name) {
    case "play": return <svg {...p}><path d="M8 5.5v13l11-6.5z" fill="currentColor" /></svg>;
    case "pause": return <svg {...p}><path d="M7 5h3.5v14H7zM13.5 5H17v14h-3.5z" fill="currentColor" /></svg>;
    case "keep": return <svg {...p}><path d="M6 3h12v18l-6-4-6 4z" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" /></svg>;
    case "kept": return <svg {...p}><path d="M6 3h12v18l-6-4-6 4z" fill="currentColor" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" /></svg>;
    case "trash": return <svg {...p}><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>;
    case "prev": return <svg {...p}><path d="M6 5v14M19 5l-9 7 9 7z" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" /></svg>;
    case "next": return <svg {...p}><path d="M18 5v14M5 5l9 7-9 7z" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" /></svg>;
    case "folder": return <svg {...p}><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" /></svg>;
    case "clip": return <svg {...p}><path d="M6 4v16M18 4v16M6 8h12M6 16h12" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" /></svg>;
    case "warn": return <svg {...p}><path d="M12 4l9 16H3z M12 10v4 M12 17v.5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>;
    case "full": return <svg {...p}><path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>;
    case "unfull": return <svg {...p}><path d="M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>;
    case "sound": return <svg {...p}><path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z" fill="currentColor" /><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" /></svg>;
    case "muted": return <svg {...p}><path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z" fill="currentColor" /><path d="M16 9.5l5 5M21 9.5l-5 5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" /></svg>;
    case "list": return <svg {...p}><path d="M9 6h11M9 12h11M9 18h11M4 6h.5M4 12h.5M4 18h.5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" /></svg>;
    case "close": return <svg {...p}><path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" /></svg>;
  }
}

export const PlayIcon = () => <Icon name="play" size={12} />;

/** Pictures already shown, by address. Changing page throws the previews away,
 *  and each new one had to open a file of over a gigabyte and seek in it. */
const stills = new Map<string, HTMLCanvasElement>();
/** About 1 MB each; the oldest go first. */
const STILLS_MAX = 40;
/** Wide enough for the biggest preview on a sharp screen. */
const STILL_WIDTH = 800;

/** Keeps what a preview shows, if its picture is there. */
function keepStill(url: string, video: HTMLVideoElement) {
  if (video.readyState < HTMLMediaElement.HAVE_CURRENT_DATA || video.seeking || !video.videoWidth) return;
  const still = document.createElement("canvas");
  still.width = Math.min(STILL_WIDTH, video.videoWidth);
  still.height = Math.round(still.width * video.videoHeight / video.videoWidth);
  still.getContext("2d")?.drawImage(video, 0, 0, still.width, still.height);
  stills.set(url, still);
  if (stills.size > STILLS_MAX) stills.delete(stills.keys().next().value!);
}

/** A still from the recording, taken at `at` seconds of video time. */
function Thumb({ rec, at }: { rec: Recording; at: number }) {
  const url = `${videoUrl(rec)}#t=${at.toFixed(1)}`;
  return <Still key={url} url={url} />;
}

function Still({ url }: { url: string }) {
  const [kept] = useState(() => stills.get(url));
  const video = useRef<HTMLVideoElement>(null);
  const picture = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const v = video.current;
    if (kept) picture.current?.getContext("2d")?.drawImage(kept, 0, 0);
    // On the way out, when the picture has surely been on screen.
    return () => { if (v) keepStill(url, v); };
  }, []); // eslint-disable-line
  return kept
    ? <canvas ref={picture} className="rec-thumb-media" width={kept.width} height={kept.height} />
    : <video ref={video} className="rec-thumb-media" src={url} preload="metadata" muted playsInline />;
}

/** Deletes after a grace period unless undone. Deletes immediately if the
 *  component unmounts while the period is running. */
function useDeferredDelete(id: string) {
  const [pending, setPending] = useState(false);
  const timer = useRef<number | null>(null);
  const pendingRef = useRef(false);
  const commit = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    pendingRef.current = false;
    invoke("delete_recording", { id }).catch(() => {});
  };
  useEffect(() => () => { if (pendingRef.current) commit(); }, [id]); // eslint-disable-line
  return {
    pending,
    start: () => {
      setPending(true);
      pendingRef.current = true;
      timer.current = window.setTimeout(commit, UNDO_MS);
    },
    undo: () => {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
      pendingRef.current = false;
      setPending(false);
    },
  };
}

function KeepButton({ rec, compact }: { rec: Recording; compact?: boolean }) {
  const toggle = () => invoke("set_recording_kept", { id: rec.id, kept: !rec.kept }).catch(() => {});
  return (
    <button className={`rec-btn rec-keep ${rec.kept ? "is-kept" : ""} ${compact ? "rec-keep-compact" : ""}`}
      onClick={toggle} aria-pressed={rec.kept}
      aria-label={compact ? (rec.kept ? "Unkeep recording" : "Keep recording") : undefined}
      title={rec.kept ? "Kept: never deleted automatically" : `Keep: exempt from the last-${KEEP_RECENT} rotation`}>
      <Icon name={rec.kept ? "kept" : "keep"} size={compact ? 14 : 15} />
      {!compact && (rec.kept ? "Kept" : "Keep")}
    </button>
  );
}

// ---------- post-game card ----------

/** One row in the post-game summary, where the scoreboard matters most. */
export function RecordingCard({ rec, onWatch, onReview }: {
  rec: Recording; onWatch: (rec: Recording, at?: number) => void;
  onReview?: (title: string, items: ReviewItem[], show?: ReviewShow) => void;
}) {
  const [confirming, setConfirming] = useState(false);
  const del = useDeferredDelete(rec.id);
  const best = bestMoment(rec);
  const openAt = best ? toVideo(rec, best.time - LEAD) : 0;
  const review = useMemo(() => reviewItems(rec), [rec]);

  if (del.pending) {
    return (
      <div className="rec-deleted">
        <span><Icon name="trash" size={15} /> Recording deleted · {fmtSize(rec.bytes)} freed</span>
        <button className="rec-btn rec-btn-quiet" onClick={del.undo}>Undo</button>
      </div>
    );
  }

  const keyMoments = rec.moments.filter(m => bucketOf(m)).length;
  return (
    <section className="rec-card rec-card-compact" aria-label="Game recording">
      <button className="rec-card-thumb" onClick={() => onWatch(rec, openAt)} aria-label="Watch recording">
        <Thumb rec={rec} at={openAt + LEAD} />
        <span className="rec-thumb-play"><Icon name="play" size={14} /></span>
      </button>
      <div className="rec-card-body">
        <div className="rec-compact-title">{rec.interrupted ? `Only ${fmtClock(rec.duration_secs)} of your game was recorded` : "Your game is ready to watch"}</div>
        <div className="rec-meta">
          {[best ? `Opens at your ${best.title.toLowerCase()} · ${fmtClock(best.time - LEAD)}` : fmtClock(gameLength(rec)),
            keyMoments ? `${keyMoments} key moments` : null, fmtSize(rec.bytes)].filter(Boolean).join(" · ")}
        </div>
      </div>
      <div className="rec-compact-actions">
        {onReview && review.length > 0 && (
          <button className="rec-btn rec-btn-quiet rec-review-btn" onClick={() => onReview("Review", review, "all")}
            title="Plays only your good plays, deaths and mistakes">Review {fmtClock(reviewSecs(review))}</button>
        )}
        <button className="rec-btn rec-watch" onClick={() => onWatch(rec, openAt)}><Icon name="play" />Watch</button>
        <KeepButton rec={rec} />
        {confirming ? (
          <span className="rec-inline-confirm">
            Delete {fmtSize(rec.bytes)}?
            <button className="rec-btn rec-danger rec-btn-sm" onClick={() => { setConfirming(false); del.start(); }}>Delete</button>
            <button className="rec-btn rec-btn-quiet rec-btn-sm" onClick={() => setConfirming(false)}>Cancel</button>
          </span>
        ) : (
          <button className="rec-btn rec-icon" aria-label="Delete recording" onClick={() => setConfirming(true)}><Icon name="trash" size={15} /></button>
        )}
      </div>
    </section>
  );
}

// ---------- teasers ----------

/** Seconds a teaser shows around the play. */
const TEASER_BEFORE = 4;
const TEASER_AFTER = 2;

/** A still from the play that comes to life under the mouse. */
function Teaser({ rec, play, onWatch }: { rec: Recording; play: GoodPlay; onWatch: (rec: Recording, at?: number) => void }) {
  const video = useRef<HTMLVideoElement>(null);
  const still = toVideo(rec, play.end), from = toVideo(rec, play.start - TEASER_BEFORE), to = toVideo(rec, play.end + TEASER_AFTER);
  const start = () => { const v = video.current; if (!v) return; v.currentTime = from; v.play().catch(() => {}); };
  const stop = () => { const v = video.current; if (!v) return; v.pause(); v.currentTime = still; };
  return (
    <button type="button" className="rec-teaser" onClick={() => onWatch(rec, toVideo(rec, play.start - LEAD))}
      onMouseEnter={start} onMouseLeave={stop} onFocus={start} onBlur={stop} aria-label={`Watch: ${play.title} at ${fmtClock(play.start)}`}>
      <span className="rec-teaser-video">
        <video ref={video} src={`${videoUrl(rec)}#t=${still.toFixed(1)}`} preload="metadata" muted playsInline
          onTimeUpdate={e => { const v = e.currentTarget; if (!v.paused && v.currentTime >= to) v.currentTime = from; }}
          onEnded={start} />
        <span className="rec-thumb-play"><Icon name="play" size={14} /></span>
      </span>
      <span className="rec-teaser-text">
        <strong>{play.title}</strong>
        {play.note && <span>{play.note}</span>}
        <span className="rec-teaser-time">{fmtClock(play.start)}</span>
      </span>
    </button>
  );
}

/** The really good plays of the game just shown; nothing without any. */
export function PlayTeasers({ rec, onWatch }: { rec: Recording; onWatch: (rec: Recording, at?: number) => void }) {
  const plays = useMemo(() => bestPlays(rec), [rec]);
  if (plays.length === 0) return null;
  return (
    <section className="rec-teasers" aria-label={plays.length === 1 ? "Your best play" : "Your best plays"}>
      <span className="q-label">{plays.length === 1 ? "Your best play" : "Your best plays"}</span>
      <div>{plays.map(p => <Teaser key={p.start} rec={rec} play={p} onWatch={onWatch} />)}</div>
    </section>
  );
}

// ---------- player ----------

/** A short review: only the listed stretches, one after the other, possibly
 *  from several recordings. The player shows one recording; the caller swaps
 *  it when `onIndex` moves to an item of another. */
export interface Review {
  title: string;
  items: ReviewItem[];
  index: number;
  onIndex: (index: number) => void;
  /** Set for the review of one game, which can be narrowed to one side. */
  show?: ReviewShow;
  onShow: (show: ReviewShow) => void;
  /** Leave the review and go on in the whole game, from here. */
  onFullGame: (at: number) => void;
}

// The player's own fullscreen, kept here because a review opens a new player for
// each recording and must stay in fullscreen in between. `windowWasFull`: the
// app was already in fullscreen (green button), so leaving keeps it there.
let wentFull = false;
let windowWasFull = false;
let sawFull = false;
let openPlayers = 0;

function enterFull() {
  const win = getCurrentWindow();
  wentFull = true;
  sawFull = false;
  return win.isFullscreen().then(f => {
    windowWasFull = !!f;
    sawFull = !!f;
    if (!f) return win.setFullscreen(true);
  });
}

function leaveFull() {
  if (!wentFull) return;
  wentFull = false;
  if (!windowWasFull) getCurrentWindow().setFullscreen(false).catch(() => {});
}

/** Fullscreen of the player. Left again once the last player is gone. */
function useFullscreen(): [boolean, (on: boolean) => void] {
  const [full, setFull] = useState(wentFull);
  const set = (on: boolean) => {
    setFull(on);
    if (on) enterFull().catch(() => { wentFull = false; setFull(false); });
    else leaveFull();
  };
  useEffect(() => {
    openPlayers++;
    // Left with the green button or a system shortcut. Only counts once the
    // window has been in fullscreen: it also resizes on the way in.
    const unlisten = getCurrentWindow().onResized(() => {
      getCurrentWindow().isFullscreen().then(f => {
        if (!wentFull) return;
        if (f) sawFull = true;
        else if (sawFull) { wentFull = false; setFull(false); }
      }).catch(() => {});
    });
    return () => {
      openPlayers--;
      unlisten.then(fn => fn()).catch(() => {});
      setTimeout(() => { if (openPlayers === 0) leaveFull(); }, 200);
    };
  }, []);
  return [full, set];
}

/** Fullscreen: how long the controls stay without a mouse move or key press. Paused they
 *  stay longer, but go too: they cover the minimap. */
const FADE_PLAYING = 2500;
const FADE_PAUSED = 6000;

const savedList = () => { try { return localStorage.getItem("fogchamp.player.list") !== "off"; } catch { return true; } };

/** Volume (0-1) and mute, the same for every recording and kept for next time. */
interface Sound { volume: number; muted: boolean }
const savedSound = (): Sound => {
  try {
    const s = JSON.parse(localStorage.getItem("fogchamp.player.sound") ?? "");
    return { volume: Math.min(1, Math.max(0, Number(s.volume))) || 0, muted: s.muted === true };
  } catch { return { volume: 1, muted: false }; }
};

/** A button that mutes, with a slider above it while the mouse is there. */
function Volume({ sound, onChange }: { sound: Sound; onChange: (s: Sound) => void }) {
  const silent = sound.muted || sound.volume === 0;
  const shown = silent ? 0 : Math.round(sound.volume * 100);
  return (
    <div className="rec-vol">
      <button className="rec-btn rec-icon" aria-label={silent ? "Unmute" : "Mute"} onClick={() => onChange(toggleMute(sound))}>
        <Icon name={silent ? "muted" : "sound"} size={18} />
      </button>
      <div className="rec-vol-pop">
        <div className="rec-vol-box">
          {/* Lets go of the keyboard after a drag, so Space plays again. */}
          <input type="range" min={0} max={100} step={5} value={shown} aria-label="Volume" style={{ ["--vol" as string]: `${shown}%` }}
            onChange={(e) => { const v = Number(e.target.value) / 100; onChange(v > 0 ? { volume: v, muted: false } : { ...sound, muted: true }); }}
            onPointerUp={(e) => e.currentTarget.blur()} />
          <span>{shown}%</span>
        </div>
      </div>
    </div>
  );
}
const toggleMute = (s: Sound): Sound => s.muted || s.volume === 0 ? { volume: s.volume || 0.5, muted: false } : { ...s, muted: true };

export function RecordingPlayer({ rec, startAt, champions, onClose, review, below, seekRef }: {
  rec: Recording; startAt?: number; champions: ChampionMap; onClose: () => void; review?: Review;
  /** The game's post-game screen, under the player. */
  below?: ReactNode;
  /** Filled with a jump to a time in the video, for `below`. */
  seekRef?: RefObject<((t: number) => void) | null>;
}) {
  const page = useRef<HTMLDivElement>(null);
  // Whether the player is scrolled past, so the bar leads back up.
  const [isBelow, setIsBelow] = useState(false);
  const scrollTo = (down: boolean) => page.current?.scrollTo({
    top: down ? page.current.querySelector(".rec-view")?.clientHeight ?? 0 : 0,
    behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth",
  });
  const video = useRef<HTMLVideoElement>(null);
  const [now, setNow] = useState(startAt ?? 0);
  const [playing, setPlaying] = useState(false);
  const [rate, setRate] = useState(1);
  const [show, setShow] = useState<Record<Bucket, boolean>>({ kill: true, death: true, obj: true, mistake: true });
  const [selected, setSelected] = useState<KeyMoment | null>(null);
  const [hoverX, setHoverX] = useState<number | null>(null);
  const [confirmDel, setConfirmDel] = useState(false);
  const [mediaLen, setMediaLen] = useState(0);
  const [videoFailed, setVideoFailed] = useState(false);
  // Until the first picture: a blank stage otherwise looks like a black video.
  const [ready, setReady] = useState(false);
  const opened = useRef(performance.now());
  const note = (text: string) => { invoke("log_playback", { id: rec.id, note: text }).catch(() => {}); };
  const [clip, setClip] = useState<ClipRange | null>(null);
  // Interrupted recordings may not know their length until the video loads.
  const len = rec.duration_secs || mediaLen || 1;
  const listRef = useRef<HTMLDivElement>(null);

  const allMoments = useMemo(() => withMistakes(rec), [rec]);
  const moments = allMoments.filter(m => { const b = bucketOf(m); return b && show[b]; });
  const gameNow = Math.max(0, now - offsetOf(rec));
  const item = review?.items[review.index];
  const hasBoth = useMemo(() => !!review?.show && reviewItems(rec, "good").length > 0 && reviewItems(rec, "bad").length > 0, [rec, !review?.show]);
  const [reviewDone, setReviewDone] = useState(false);
  const [full, setFull] = useFullscreen();
  const [list, setList] = useState(savedList);
  const showList = (on: boolean) => { setList(on); try { localStorage.setItem("fogchamp.player.list", on ? "on" : "off"); } catch { /* only not remembered */ } };
  const [clipOpen, setClipOpen] = useState(false);

  // In fullscreen the controls lie over the picture and fade while only watching.
  const [idle, setIdle] = useState(false);
  const fade = useRef(0);
  const overControls = useRef(false);
  // Something is waiting for an answer, or there is no picture to uncover.
  const hold = !full || confirmDel || videoFailed || !ready || reviewDone;
  const wake = () => {
    setIdle(false);
    clearTimeout(fade.current);
    if (hold) return;
    fade.current = window.setTimeout(() => {
      if (playing || !overControls.current) setIdle(true);
    }, playing ? FADE_PLAYING : FADE_PAUSED);
  };
  useEffect(() => { wake(); return () => clearTimeout(fade.current); }, [playing, hold]); // eslint-disable-line
  // The page's own cursor only changes with the next mouse move on a Mac.
  useEffect(() => { if (full && idle) invoke("hide_cursor").catch(() => {}); }, [full, idle]);

  // Smooth playhead: timeupdate fires only ~4 times a second.
  useEffect(() => {
    if (!playing) return;
    let raf = 0;
    const tick = () => { if (video.current) setNow(video.current.currentTime); raf = requestAnimationFrame(tick); };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing]);

  useEffect(() => { if (video.current) video.current.playbackRate = rate; }, [rate]);
  const [sound, setSoundState] = useState(savedSound);
  const setSound = (s: Sound) => { setSoundState(s); try { localStorage.setItem("fogchamp.player.sound", JSON.stringify(s)); } catch { /* only not remembered */ } };
  useEffect(() => { if (video.current) { video.current.volume = sound.volume; video.current.muted = sound.muted; } }, [sound]);

  const seek = (t: number) => {
    const v = Math.min(Math.max(0, t), len);
    if (video.current) video.current.currentTime = v;
    setNow(v);
  };
  const jump = (m: KeyMoment) => { setSelected(m); seek(toVideo(rec, m.time - LEAD)); video.current?.play().catch(() => {}); };
  const toggle = () => { const v = video.current; if (!v) return; if (v.paused) v.play().catch(() => {}); else v.pause(); };
  if (seekRef) seekRef.current = (t) => { setSelected(null); seek(t); video.current?.play().catch(() => {}); scrollTo(false); };
  const playItem = () => { if (!item) return; setReviewDone(false); seek(item.from); video.current?.play().catch(() => {}); };
  const goTo = (index: number) => {
    if (!review || index < 0 || index >= review.items.length) return;
    if (index === review.index) playItem(); else review.onIndex(index);
  };
  const advance = () => {
    if (!review) return;
    if (review.index + 1 < review.items.length) review.onIndex(review.index + 1);
    else { video.current?.pause(); setReviewDone(true); }
  };
  // A new item in the same recording: go there. The first one is where the
  // video opens.
  const itemKey = item && `${review?.index} ${item.from} ${item.to}`;
  const shownItem = useRef(itemKey);
  useEffect(() => {
    if (!itemKey || shownItem.current === itemKey) return;
    shownItem.current = itemKey;
    playItem();
  }, [itemKey]); // eslint-disable-line
  // On to the next one at the end of the stretch, but not after the player has
  // gone elsewhere in the game.
  useEffect(() => {
    if (item && playing && !reviewDone && now >= item.to && now < item.to + 2) advance();
  }, [now, playing]); // eslint-disable-line

  const nextM = moments.find(m => toVideo(rec, m.time - LEAD) > now + 0.5);
  const prevM = [...moments].reverse().find(m => toVideo(rec, m.time - LEAD) < now - 1.5);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      if (document.querySelector(".profile-overlay")) return; // a player's profile lies on top
      const k = e.key.toLowerCase();
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (k === "h" && full) { if (idle) wake(); else setIdle(true); return; }
      if (k === "f") { setFull(!full); return; }
      if (k === "escape") { if (full) setFull(false); else onClose(); return; }
      wake();
      if (k === " " || k === "k") { e.preventDefault(); toggle(); }
      else if (k === "m") setSound(toggleMute(sound));
      else if (k === "j") seek(now - 5);
      else if (k === "l") seek(now + 5);
      else if (review && k === "arrowright") { e.preventDefault(); goTo(review.index + 1); }
      else if (review && k === "arrowleft") { e.preventDefault(); goTo(review.index - 1); }
      else if (k === "arrowright" && nextM) { e.preventDefault(); jump(nextM); }
      else if (k === "arrowleft" && prevM) { e.preventDefault(); jump(prevM); }
      else if (k === "i") setClip(clipFrom(now, clip, len));
      else if (k === "o") setClip(clipTo(now, clip));
    };
    // Capture: before the profile on top closes itself on the same Escape.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  // The moment on screen: the one just jumped to while its lead-in and
  // aftermath play, else the latest one passed in the last 6 s.
  const active = (selected && gameNow >= selected.time - LEAD - 0.5 && gameNow <= selected.time + 6) ? selected
    : [...moments].reverse().find(m => m.time <= gameNow + 0.25 && gameNow - m.time <= 6) ?? null;
  const listActive = active ?? [...moments].reverse().find(m => m.time <= gameNow) ?? null;

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(".rec-row.is-active");
    el?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [listActive]);

  // Gold lead curve, drawn in video time so it lines up with the markers.
  const gold = useMemo(() => {
    const pts = rec.gold_timeline;
    if (pts.length < 2) return null;
    // From the biggest lead to the biggest deficit, so a game that went one way
    // does not leave half of it empty. Small ones are not blown up.
    const high = Math.max(500, ...pts.map(p => p.gold_diff)), low = Math.min(-500, ...pts.map(p => p.gold_diff));
    const x = (t: number) => ((toVideo(rec, t) / len) * 1000).toFixed(1);
    const y = (v: number) => 2 + ((high - v) / (high - low)) * 56;
    const zero = y(0);
    const line = pts.map((p, i) => `${i ? "L" : "M"}${x(p.game_time)},${y(p.gold_diff).toFixed(1)}`).join(" ");
    return { zero, line, area: `${line} L${x(pts[pts.length - 1].game_time)},${zero} L${x(pts[0].game_time)},${zero} Z` };
  }, [rec]); // eslint-disable-line

  const champ = champions[String(rec.champion_id)];
  const pct = (t: number) => `${(t / len) * 100}%`;
  const kda = `${rec.kills} / ${rec.deaths} / ${rec.assists}`;

  const onTrack = (e: React.MouseEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  };

  return (
    <div className={`rec-player ${full ? "is-full" : ""} ${full && idle ? "is-idle" : ""} ${review ? "has-review" : ""} ${below ? "has-below" : ""} ${gold ? "has-gold" : ""}`} role="dialog" aria-label="Recording player" ref={page}
      onScroll={(e) => setIsBelow(e.currentTarget.scrollTop > e.currentTarget.clientHeight / 2)}
      onMouseMove={(e) => { if (e.movementX || e.movementY) wake(); }} onMouseDown={wake} onWheel={wake} onFocusCapture={wake}>
      <div className="rec-view">
      <div className="rec-stage">
        <video ref={video} className="rec-video" src={videoUrl(rec)} preload="auto" playsInline
          onLoadedMetadata={(e) => { setMediaLen(e.currentTarget.duration || 0); e.currentTarget.currentTime = startAt ?? 0; e.currentTarget.playbackRate = rate; e.currentTarget.play().catch(() => {}); }}
          onLoadedData={(e) => {
            if (ready) return;
            setReady(true);
            const v = e.currentTarget;
            note(`first picture after ${((performance.now() - opened.current) / 1000).toFixed(1)} s, ${v.videoWidth}x${v.videoHeight}, ${Math.round(v.duration)} s long`);
          }}
          onError={(e) => { setVideoFailed(true); const er = e.currentTarget.error; note(`failed, code ${er?.code ?? "?"}: ${er?.message ?? ""}`); }}
          onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => { setPlaying(false); if (item && now >= item.from) advance(); }}
          onTimeUpdate={(e) => { if (!playing) setNow(e.currentTarget.currentTime); }}
          onClick={toggle} onDoubleClick={() => setFull(!full)} />
        {active && (!review || idle) && (
          <div className="rec-toast" key={`${active.kind}-${active.time}`}>
            <span className={`rec-mk ${markClass(active)}`} />
            <span className="rec-toast-title">{active.title}</span>
            {active.detail && <span className="rec-toast-detail">{active.detail}</span>}
            <span className="rec-toast-time">{fmtClock(active.time)}</span>
          </div>
        )}
        {videoFailed ? (
          <div className="rec-stage-error" role="status">
            <Icon name="warn" size={20} />
            <span>This video can't be played. The file may have been moved or deleted.</span>
          </div>
        ) : !ready ? (
          <div className="rec-stage-error" role="status"><span>Opening the video…</span></div>
        ) : reviewDone && review ? (
          <div className="rec-stage-error rec-review-done" role="status">
            <span>{review.items.length === 1 ? "That was the only one." : `That was all ${review.items.length}.`}</span>
            <div>
              <button className="rec-btn rec-watch" onClick={() => goTo(0)}>Watch again</button>
              <button className="rec-btn rec-btn-quiet" onClick={onClose}>Close</button>
            </div>
          </div>
        ) : !playing && !idle && (
          <button className="rec-stage-play" onClick={toggle} aria-label="Play"><Icon name="play" size={26} /></button>
        )}
        {!full && <>
          <span className="rec-badge rec-stage-rate">{rate}×</span>
          <button className="rec-btn rec-icon rec-stage-full" aria-label="Fullscreen" onClick={() => setFull(true)}><Icon name="full" size={17} /></button>
        </>}
      </div>

      {/* Around the picture, or over it in fullscreen, where only the parts themselves take the mouse. */}
      <div className="rec-chrome" onMouseOver={(e) => { overControls.current = e.target !== e.currentTarget; }} onMouseLeave={() => { overControls.current = false; }}>
        <header className="rec-player-head">
          <div className="rec-player-title">
            <button className="rec-btn rec-btn-quiet" onClick={onClose}>&larr; Back</button>
            <span className="rec-sep" />
            <span className={`rec-result ${resultClass(rec)}`}>{resultLabel(rec)}</span>
            <span className="rec-player-sub">
              {[champ?.name, rec.queue, (rec.kills || rec.deaths || rec.assists) ? kda : "", fmtWhen(rec.created_at)].filter(Boolean).join(" · ")}
            </span>
          </div>
          <div className="rec-player-actions">
            <KeepButton rec={rec} />
            {confirmDel ? (
              <span className="rec-inline-confirm">
                Delete {fmtSize(rec.bytes)}?
                <button className="rec-btn rec-danger rec-btn-sm" onClick={() => { invoke("delete_recording", { id: rec.id }).finally(onClose); }}>Delete</button>
                <button className="rec-btn rec-btn-quiet rec-btn-sm" onClick={() => setConfirmDel(false)}>Cancel</button>
              </span>
            ) : (
              <button className="rec-btn rec-icon" aria-label="Delete recording" onClick={() => setConfirmDel(true)}><Icon name="trash" size={15} /></button>
            )}
            <button className="rec-btn rec-icon" aria-label="Close player" onClick={onClose}><Icon name="close" size={15} /></button>
          </div>
        </header>
        {review && item && (
          <div className="rec-review" aria-live="polite">
            <span className="rec-review-count">{review.index + 1} of {review.items.length}</span>
            <div className="rec-review-text">
              <strong><ToneMark item={item} />{item.title}</strong>
              {item.note && <span>{item.note}</span>}
            </div>
            <button className="rec-btn rec-btn-quiet" onClick={() => goTo(review.index - 1)} disabled={review.index === 0}>Previous</button>
            <button className="rec-btn rec-btn-quiet" onClick={() => goTo(review.index + 1)} disabled={review.index + 1 === review.items.length}>Next</button>
            <button className="rec-btn rec-btn-quiet" onClick={() => review.onFullGame(now)}>Full game</button>
          </div>
        )}
        <div className="rec-middle">
          {(list || !full) && <aside className="rec-side">
            <div className="rec-side-head">
              <h3>{review ? review.title : "Key moments"}</h3>
              <span>{review ? fmtClock(reviewSecs(review.items)) : `${moments.length} of ${allMoments.filter(m => bucketOf(m)).length}`}</span>
            </div>
            {review?.show && hasBoth && (
              <div className="rec-review-show">
                <Segmented size="sm" label="Show in the review" value={review.show} onChange={review.onShow}
                  options={[{ value: "all", label: "All" }, { value: "good", label: "Good plays" }, { value: "bad", label: "Mistakes" }]} />
              </div>
            )}
            <div className="rec-side-list" ref={listRef}>
              {review?.items.map((i, n) => (
                <button key={`${i.recId}-${i.time}`} className={`rec-row ${n === review.index ? "is-active" : ""}`} onClick={() => goTo(n)}>
                  <span className="rec-row-time">{fmtClock(i.time)}</span>
                  <ToneMark item={i} />
                  <span className="rec-row-text">
                    <span className="rec-row-title">{i.title}</span>
                    {review.items.some(o => o.recId !== i.recId) && <span className="rec-row-detail">{champions[String(i.championId)]?.name ?? ""}</span>}
                  </span>
                </button>
              ))}
              {!review && moments.length === 0 && (
                <div className="rec-empty">
                  {allMoments.length === 0
                    ? "No key moments were captured for this game. The timeline still works for scrubbing."
                    : "Every kind of moment is filtered out."}
                </div>
              )}
              {!review && moments.map((m, i) => (
                <button key={i} className={`rec-row ${listActive === m ? "is-active" : ""}`} onClick={() => jump(m)}>
                  <span className="rec-row-time">{fmtClock(m.time)}</span>
                  <span className={`rec-mk ${markClass(m)}`} />
                  <span className="rec-row-text">
                    <span className="rec-row-title">{m.title}</span>
                    {m.detail && <span className="rec-row-detail">{m.detail}</span>}
                  </span>
                </button>
              ))}
            </div>
            <div className="rec-keys">
              <span><kbd>&larr;</kbd> <kbd>&rarr;</kbd> {review ? "previous, next" : "moments"}</span>
              <span><kbd>J</kbd> <kbd>L</kbd> ±5s</span>
              <span><kbd>Space</kbd> play</span>
              <span><kbd>M</kbd> mute</span>
              <span><kbd>I</kbd> <kbd>O</kbd> clip</span>
              <span><kbd>F</kbd> fullscreen</span>
              {full && <span><kbd>H</kbd> hide controls</span>}
            </div>
          </aside>}
        </div>
        <div className="rec-bottom">
          <div className="rec-timeline">
            <div className="rec-track"
              onClick={(e) => seek(onTrack(e) * len)}
              onMouseMove={(e) => setHoverX(onTrack(e))}
              onMouseLeave={() => setHoverX(null)}>
              <div className="rec-track-lane" />
              <svg className="rec-gold" viewBox="0 0 1000 60" preserveAspectRatio="none" aria-hidden="true">
                {/* Blue above even and red below it, cut where the line crosses. */}
                {gold && <>
                  <clipPath id="rec-gold-ahead"><rect x="0" y="0" width="1000" height={gold.zero} /></clipPath>
                  <clipPath id="rec-gold-behind"><rect x="0" y={gold.zero} width="1000" height={60 - gold.zero} /></clipPath>
                  {(["ahead", "behind"] as const).map(side => (
                    <g key={side} className={`rec-gold-${side}`} clipPath={`url(#rec-gold-${side})`}>
                      <path d={gold.area} className="rec-gold-area" />
                      <path d={gold.line} className="rec-gold-line" />
                    </g>
                  ))}
                </>}
                <line x1="0" y1={gold?.zero ?? 30} x2="1000" y2={gold?.zero ?? 30} className="rec-gold-zero" />
              </svg>
              <div className="rec-played" style={{ width: pct(now) }} />
              {review?.items.filter(i => i.recId === rec.id).map(i => (
                <div key={i.time} className={`rec-review-band is-${i.tone}`} style={{ left: pct(i.from), width: pct(i.to - i.from) }} />
              ))}
              {clip && <div className="rec-clip-band" style={{ left: pct(clip.a), width: pct(clip.b - clip.a) }} />}
              {moments.map((m, i) => (
                <button key={i}
                  className={`rec-mk rec-track-mk ${markClass(m)} ${selected === m ? "is-selected" : ""}`}
                  style={{ left: pct(toVideo(rec, m.time)) }}
                  onClick={(e) => { e.stopPropagation(); jump(m); }}
                  aria-label={`${m.title} at ${fmtClock(m.time)}`} />
              ))}
              {hoverX !== null && (
                <div className="rec-hover" style={{ left: `${hoverX * 100}%` }}>
                  <span className="rec-hover-time">{fmtClock(hoverX * len - offsetOf(rec))}</span>
                </div>
              )}
              <div className="rec-head" style={{ left: pct(now) }}><span /></div>
              {gold && <span className="rec-gold-label">Gold lead</span>}
            </div>
            <div className="rec-axis">
              {[0, 0.2, 0.4, 0.6, 0.8, 1].map(f => <span key={f}>{fmtClock(f * gameLength(rec))}</span>)}
            </div>
          </div>
          <div className="rec-controls">
            <div className="rec-controls-group">
              <button className="rec-btn rec-icon" onClick={() => prevM && jump(prevM)} disabled={!prevM} aria-label="Previous moment"><Icon name="prev" /></button>
              <button className="rec-btn rec-step" onClick={() => seek(now - 5)} aria-label="Back 5 seconds">−5s</button>
              <button className="rec-btn rec-playbtn" onClick={toggle} aria-label={playing ? "Pause" : "Play"}><Icon name={playing ? "pause" : "play"} size={18} /></button>
              <button className="rec-btn rec-step" onClick={() => seek(now + 5)} aria-label="Forward 5 seconds">+5s</button>
              <button className="rec-btn rec-icon" onClick={() => nextM && jump(nextM)} disabled={!nextM} aria-label="Next moment"><Icon name="next" /></button>
              <span className="rec-clock">{fmtClock(gameNow)} <span>/ {fmtClock(gameLength(rec))}</span></span>
              <Volume sound={sound} onChange={setSound} />
            </div>
            <div className="rec-controls-group">
              {([["kill", "Kills", "rec-mk-kill"], ["death", "Deaths", "rec-mk-death"], ["obj", "Objectives", "rec-mk-obj"],
                ...(rec.mistakes?.length ? [["mistake", "Mistakes", "rec-mk-mistake"] as const] : [])] as const).map(([b, label, cls]) => (
                <button key={b} className={`rec-btn rec-filter ${show[b] ? "is-on" : ""}`} aria-pressed={show[b]}
                  onClick={() => setShow({ ...show, [b]: !show[b] })}>
                  <span className={`rec-mk rec-mk-sm ${cls}`} />{label}
                </button>
              ))}
              <div className="rec-seg" role="group" aria-label="Playback speed">
                {[0.5, 1, 1.5, 2].map(v => (
                  <button key={v} className={`rec-btn ${rate === v ? "is-on" : ""}`} aria-pressed={rate === v} onClick={() => setRate(v)}>{v}×</button>
                ))}
              </div>
              {full && <>
                <button className={`rec-btn rec-step ${clipOpen || clip ? "is-on" : ""}`} aria-pressed={clipOpen || !!clip}
                  onClick={() => { if (clipOpen || clip) { setClipOpen(false); setClip(null); } else setClipOpen(true); }}><Icon name="clip" size={14} />Clip</button>
                <button className={`rec-btn rec-icon ${list ? "is-on" : ""}`} aria-pressed={list} aria-label={review ? "Review list" : "Key moments"} onClick={() => showList(!list)}><Icon name="list" size={17} /></button>
                <button className="rec-btn rec-icon" aria-label="Leave fullscreen" onClick={() => setFull(false)}><Icon name="unfull" size={17} /></button>
              </>}
            </div>
          </div>
          {(!full || clipOpen || clip) && <ClipBar rec={rec} now={now} len={len} moment={selected} champ={champ?.name} range={clip} setRange={setClip} />}
        </div>
      </div>
      </div>
      {below && !full && (
        <section className="rec-below">
          <div className="rec-below-bar">
            <span className="q-label">Post-game</span>
            <button className="rec-btn rec-btn-quiet rec-btn-sm" onClick={() => scrollTo(!isBelow)}>{isBelow ? "↑ Back to the video" : "↓ Show"}</button>
          </div>
          {below}
        </section>
      )}
    </div>
  );
}

// ---------- clip export ----------

/** A clip in video seconds. */
interface ClipRange { a: number; b: number }

interface ClipResult { path: string; start_secs: number; end_secs: number; duration_secs: number; bytes: number }

/** Length a one-click clip gets, and the span around a key moment. */
const CLIP_DEFAULT = 20;
const CLIP_AROUND = 10;

const clipFrom = (t: number, cur: ClipRange | null, len: number): ClipRange =>
  ({ a: t, b: cur && cur.b > t + 1 ? cur.b : Math.min(len, t + CLIP_DEFAULT) });
const clipTo = (t: number, cur: ClipRange | null): ClipRange =>
  ({ a: cur && cur.a < t - 1 ? cur.a : Math.max(0, t - CLIP_DEFAULT), b: t });

const revealLabel = navigator.userAgent.includes("Windows") ? "Show in Explorer" : "Show in Finder";

/** Mark a range and copy it into an MP4 in Downloads. The backend copies
 * the samples without re-encoding, so the clip starts on the keyframe at or
 * before the mark (recordings have one every 2 s). */
function ClipBar({ rec, now, len, moment, champ, range, setRange }: {
  rec: Recording; now: number; len: number; moment: KeyMoment | null; champ?: string;
  range: ClipRange | null; setRange: (r: ClipRange | null) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<ClipResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  // A new range makes the last result stale.
  useEffect(() => { setDone(null); setError(null); }, [range?.a, range?.b]);

  const set = (r: ClipRange | null) => setRange(r && { a: Math.max(0, r.a), b: Math.min(len, r.b) });
  const dur = range ? range.b - range.a : 0;
  const estimate = rec.bytes && len > 1 ? (rec.bytes / len) * (dur + 1) : 0;

  const exportClip = () => {
    if (!range || busy) return;
    setBusy(true); setError(null); setDone(null);
    const at = fmtClock(range.a - offsetOf(rec)).replace(/:/g, "m") + "s";
    invoke<ClipResult>("export_clip", { id: rec.id, start: range.a, end: range.b, title: [champ, at].filter(Boolean).join(" ") })
      .then(setDone)
      .catch(e => setError(String(e)))
      .finally(() => setBusy(false));
  };

  const early = done ? range!.a - done.start_secs : 0;
  return (
    <div className="rec-clip" aria-label="Export a clip">
      <span className="rec-clip-label"><Icon name="clip" size={14} />Clip</span>
      <button className="rec-btn rec-btn-quiet rec-btn-sm" onClick={() => set(clipFrom(now, range, len))}>Set start</button>
      <button className="rec-btn rec-btn-quiet rec-btn-sm" onClick={() => set(clipTo(now, range))}>Set end</button>
      {moment && (
        <button className="rec-btn rec-btn-quiet rec-btn-sm"
          onClick={() => set({ a: toVideo(rec, moment.time - CLIP_AROUND), b: toVideo(rec, moment.time + CLIP_AROUND) })}>
          This moment ±{CLIP_AROUND}s
        </button>
      )}
      {range ? (
        <>
          <span className="rec-clip-range">
            {fmtClock(range.a - offsetOf(rec))} – {fmtClock(range.b - offsetOf(rec))}
            <span> · {fmtClock(dur)}{estimate && !done ? ` · ~${fmtSize(estimate)}` : ""}</span>
          </span>
          <button className="rec-btn rec-icon rec-clip-clear" aria-label="Clear clip" onClick={() => setRange(null)}><Icon name="close" size={13} /></button>
          <span className="rec-clip-spacer" />
          {error && <span className="rec-clip-error" title={error}>{error}</span>}
          {done ? (
            <span className="rec-clip-done"
              title={`Saved to Downloads · ${fmtClock(done.duration_secs)}${early > 0.05 ? ` · starts ${early.toFixed(1)} s early, on a keyframe` : ""}`}>
              Saved · {fmtSize(done.bytes)}
              <button className="rec-btn rec-btn-quiet rec-btn-sm" onClick={() => { invoke("reveal_clip", { path: done.path }).catch(e => setError(String(e))); }}>
                <Icon name="folder" size={14} />{revealLabel}
              </button>
            </span>
          ) : (
            <button className="rec-btn rec-btn-sm rec-clip-export" disabled={busy || dur < 1} onClick={exportClip}
              title="Copied without re-encoding: starts on the keyframe up to 2 s before the start">
              {busy ? "Exporting…" : "Export MP4"}
            </button>
          )}
        </>
      ) : (
        <span className="rec-clip-hint">Mark a start and an end to save a clip you can share.</span>
      )}
    </div>
  );
}

// ---------- library ----------

export function RecordingsLibrary({ recordings, spaceGb, recordingOn, permission, onPermission, status, champions, iconUrl, onWatch }: {
  recordings: Recording[]; recordingOn: boolean; permission: boolean; onPermission: () => void; status: RecordingStatus;
  /** Room for recent recordings in GB, 0 for no limit. */
  spaceGb: number;
  champions: ChampionMap; iconUrl: (key: string) => string;
  onWatch: (rec: Recording, at?: number) => void;
}) {
  const [tab, setTab] = useState<"all" | "kept">("all");
  const [expanded, setExpanded] = useState(false);
  const kept = recordings.filter(r => r.kept);
  const recent = recordings.filter(r => !r.kept);
  const sum = (rs: Recording[]) => rs.reduce((a, r) => a + r.bytes, 0);
  const keptBytes = sum(kept), recentBytes = sum(recent);
  // Scale the bar to what the rotation can grow to, so it reads as headroom.
  const perGame = recent.length ? recentBytes / recent.length : 1.6e9;
  const tenGames = perGame * KEEP_RECENT, space = spaceGb * 1e9;
  const limited = space > 0 && space < tenGames;
  const scale = Math.max(keptBytes + (limited ? space : tenGames), keptBytes + recentBytes, 1);
  const list = tab === "kept" ? kept : recordings;
  const shown = expanded ? list : list.slice(0, 8);

  return (
    <section className="rec-lib" aria-label="Recordings">
      <div className="rec-lib-head">
        <div>
          <h3 className="rec-lib-title">Recordings</h3>
          <div className="rec-lib-sub">
          {recordingOn
            ? "Every game is recorded automatically. Keep the ones worth reviewing."
            : "Recording is off. Turn on Record games to capture your next game."}
        </div>
        </div>
        <button className="rec-btn rec-btn-quiet" onClick={() => invoke("open_recordings_folder").catch(() => {})}><Icon name="folder" size={14} />Open folder</button>
      </div>

      {recordingOn && !permission ? (
        <div className="rec-alert" role="status">
          <div>
            <div className="rec-alert-title">Screen Recording permission needed</div>
            <div className="rec-alert-text">macOS is blocking it, so your games are not recorded.</div>
          </div>
          <button className="rec-btn rec-btn-quiet" onClick={onPermission}>Fix it</button>
        </div>
      ) : recordingOn && status.error ? (
        <RecordingNotice error={status.error} />
      ) : null}

      <div className="rec-storage">
        <div className="rec-storage-top">
          <span className="rec-storage-used">{fmtSize(keptBytes + recentBytes)} used</span>
          <span className="rec-storage-cap">{limited ? `Recent games get up to ${spaceGb} GB` : `Up to ~${fmtSize(scale)} with ${KEEP_RECENT} recent games`}</span>
        </div>
        <div className="rec-storage-bar">
          <span className="rec-storage-kept" style={{ width: `${(keptBytes / scale) * 100}%` }} />
          <span className="rec-storage-recent" style={{ width: `${(recentBytes / scale) * 100}%` }} />
        </div>
        <div className="rec-storage-legend">
          <span><i className="rec-swatch rec-swatch-kept" />Kept · {kept.length} · {fmtSize(keptBytes)} · never deleted</span>
          <span><i className="rec-swatch rec-swatch-recent" />Recent · {recent.length} of {KEEP_RECENT} · {fmtSize(recentBytes)} · oldest replaced first</span>
        </div>
      </div>

      <div className="rec-tabs" role="tablist">
        {([["all", "All", recordings.length], ["kept", "Kept", kept.length]] as const).map(([id, label, n]) => (
          <button key={id} role="tab" aria-selected={tab === id} className={`rec-tab ${tab === id ? "is-on" : ""}`} onClick={() => setTab(id)}>
            {label} <span className="rec-tab-count">{n}</span>
          </button>
        ))}
      </div>

      {list.length === 0 ? (
        <div className="rec-empty rec-lib-empty">
          {tab === "kept" ? "Recordings you keep show up here and are never deleted automatically."
            : recordingOn ? "Your next game will show up here." : "Turn on Record games to start."}
        </div>
      ) : (
        <div className="rec-grid">
          {shown.map(r => (
            <RecordingTile key={r.id} rec={r} champ={champions[String(r.champion_id)]} iconUrl={iconUrl} onWatch={onWatch} />
          ))}
        </div>
      )}
      {list.length > 8 && (
        <button className="rec-btn rec-btn-quiet rec-more" onClick={() => setExpanded(!expanded)}>
          {expanded ? "Show fewer" : `Show all ${list.length}`}
        </button>
      )}
    </section>
  );
}

/** One library card. Delete needs no confirmation: like the post-game
 *  card, the file goes only after a few seconds, with Undo meanwhile. */
function RecordingTile({ rec: r, champ, iconUrl, onWatch }: {
  rec: Recording; champ?: { key: string; name: string }; iconUrl: (key: string) => string;
  onWatch: (rec: Recording, at?: number) => void;
}) {
  const del = useDeferredDelete(r.id);
  const best = bestMoment(r);
  const at = best ? toVideo(r, best.time - LEAD) : 0;
  if (del.pending) {
    return (
      <div className="rec-tile rec-tile-deleted">
        <Icon name="trash" size={18} />
        <span>Recording deleted</span>
        <span className="rec-tile-deleted-meta">{fmtSize(r.bytes)} freed</span>
        <button className="rec-btn rec-btn-quiet" onClick={del.undo}>Undo</button>
      </div>
    );
  }
  return (
    <div className="rec-tile">
      <button className="rec-tile-thumb" onClick={() => onWatch(r, at)} aria-label={`Watch ${resultLabel(r)} from ${fmtWhen(r.created_at)}`}>
        <Thumb rec={r} at={at + LEAD} />
        <span className="rec-thumb-shade" />
        <span className="rec-tile-play"><Icon name="play" size={16} /></span>
        <span className="rec-badge rec-tile-len">{fmtClock(gameLength(r))}</span>
        {best && <span className="rec-tile-moment">{best.title} · {fmtClock(best.time)}</span>}
      </button>
      <div className="rec-tile-body">
        {champ && <img className="rec-tile-champ" src={iconUrl(champ.key)} alt={champ.name} />}
        <div className="rec-tile-text">
          <div className="rec-tile-line">
            <span className={`rec-result ${resultClass(r)}`}>{resultLabel(r)}</span>
            {(r.kills || r.deaths || r.assists) ? <span className="rec-tile-kda">{r.kills} / {r.deaths} / {r.assists}</span> : null}
          </div>
          <div className="rec-tile-meta">{[r.queue, fmtWhen(r.created_at), fmtSize(r.bytes)].filter(Boolean).join(" · ")}</div>
        </div>
        <div className="rec-tile-actions">
          <KeepButton rec={r} compact />
          <button className="rec-btn rec-tile-del" onClick={del.start} aria-label="Delete recording" title="Delete recording">
            <Icon name="trash" size={14} />
          </button>
        </div>
      </div>
    </div>
  );
}

/** Why the last game has no (complete) recording. */
export function RecordingNotice({ error }: { error: string }) {
  return (
    <div className="rec-alert rec-alert-soft" role="status">
      <div>
        <div className="rec-alert-title">The last game wasn't fully recorded</div>
        <div className="rec-alert-text">{error}.</div>
      </div>
    </div>
  );
}

/** Shown in the live game header while the game is being recorded. */
export function RecIndicator() {
  return <span className="rec-live" title="This game is being recorded"><span className="rec-live-dot" />REC</span>;
}

/** The small "Watch" pill for a match history row. */
export function WatchPill({ rec, onWatch }: { rec: Recording; onWatch: (rec: Recording, at?: number) => void }) {
  const best = bestMoment(rec);
  return (
    <button className="rec-pill" onClick={(e) => { e.stopPropagation(); onWatch(rec, best ? toVideo(rec, best.time - LEAD) : 0); }}
      title="Watch the recording of this game">
      <Icon name="play" size={10} />Watch
    </button>
  );
}
