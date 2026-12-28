// What went well in a game, from the moments its recording keeps. Not every
// kill: only what is worth seeing again. No UI and no Tauri calls.
import type { KeyMoment, Recording } from "./recordings";

export interface GoodPlay {
  /** First and last takedown of the fight, game time in seconds. */
  start: number;
  end: number;
  title: string;
  note: string;
  /** Good enough for a teaser after the game. */
  great: boolean;
  /** How good, to sort by. */
  score: number;
}

/** Takedowns this close together are one fight. */
const FIGHT_GAP = 12;
/** Dying this soon after the last takedown belongs to the fight. */
const DIED_AFTER = 6;
/** An objective this soon after a fight counts with it. */
const OBJECTIVE_AFTER = 45;
/** The best ones; ARAM would have dozens. */
const MOST = 6;
/** Plain kills fill up to this many when little else went well. */
const AT_LEAST = 3;
const TEASERS = 3;

const MULTI: Record<string, number> = { "Double kill": 2, "Triple kill": 3, "Quadra kill": 4, "Penta kill": 5 };
const WORTH: Record<string, number> = { Baron: 4, Inhibitor: 3, "Rift Herald": 2 };

const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const named = (o: KeyMoment) => o.title === "Baron" ? "Baron" : o.title === "Inhibitor" ? "an inhibitor" : `the ${o.title}`;
/** "You killed Vi" → "Vi" */
const victim = (m: KeyMoment) => m.detail.replace(/^You killed /, "");

/** The good plays of a game, in order. */
export function goodPlays(rec: Recording): GoodPlay[] {
  const deaths = rec.moments.filter(m => m.kind === "death").map(m => m.time);
  // An ace is a fight, not something taken after one.
  const taken = rec.moments.filter(m => m.kind === "objective" && m.ally && m.title !== "Ace");
  const takedowns = rec.moments.filter(m => m.kind === "kill" || m.kind === "assist").sort((a, b) => a.time - b.time);

  const fights: KeyMoment[][] = [];
  for (const t of takedowns) {
    const last = fights[fights.length - 1];
    if (last && t.time - last[last.length - 1].time <= FIGHT_GAP) last.push(t); else fights.push([t]);
  }

  const out: GoodPlay[] = [], plain: GoodPlay[] = [];
  for (const fight of fights) {
    const start = fight[0].time, end = fight[fight.length - 1].time;
    const kills = fight.filter(m => m.kind === "kill");
    const assists = fight.length - kills.length;
    const died = deaths.some(d => d >= start && d <= end + DIED_AFTER);
    const multi = rec.moments.filter(m => m.kind === "multikill" && m.time >= start - 1 && m.time <= end + 1)
      .reduce((best, m) => (MULTI[m.title] ?? 0) > (MULTI[best] ?? 0) ? m.title : best, "");
    const solo = kills.find(k => k.tag === "solo");
    const next = taken.filter(o => o.time > end && o.time <= end + OBJECTIVE_AFTER)
      .sort((a, b) => (WORTH[b.title] ?? 1) - (WORTH[a.title] ?? 1))[0];
    const opened = !!next && !died && (kills.length > 0 || fight.length > 1);

    const title = multi ? multi
      : fight.length >= 3 && !died ? "Won the fight"
      : solo && !died ? `Solo kill on ${victim(solo)}`
      : opened ? `${kills.length > 0 ? "Kill" : "Fight"}, then ${named(next)}`
      : "";
    if (!title) {
      if (kills.length > 0 && !died) plain.push({ start, end, title: `Kill on ${victim(kills[0])}`, note: "", great: false, score: 0 });
      continue;
    }
    const note = [
      fight.length > 1 ? `${[kills.length && count(kills.length, "kill"), assists && count(assists, "assist")].filter(Boolean).join(" and ")}${died ? "" : ", and you lived"}.` : "",
      next && !died ? `Your team took ${named(next)} ${Math.round(next.time - end)}s later.` : "",
    ].filter(Boolean).join(" ");
    const size = MULTI[multi] ?? 0, prize = opened ? WORTH[next.title] ?? 1 : 0;
    out.push({
      start, end, title, note,
      great: size >= 3 || (!died && (size === 2 || fight.length >= 5 || (fight.length >= 3 && prize >= 3))),
      score: size * 3 + fight.length + (solo ? 2 : 0) + prize + (died ? 0 : 2),
    });
  }
  for (const o of rec.moments) {
    if (o.tag === "steal") out.push({ start: o.time, end: o.time, title: `You stole ${named(o)}`, note: "", great: true, score: 12 });
  }
  return [...out.sort((a, b) => b.score - a.score).slice(0, MOST), ...plain.slice(0, Math.max(0, AT_LEAST - out.length))]
    .sort((a, b) => a.start - b.start);
}

/** The few really good ones, best first. Often none. */
export function bestPlays(rec: Recording): GoodPlay[] {
  const inVideo = (t: number) => t >= 0 && (rec.duration_secs <= 0 || t < rec.duration_secs - 1);
  return goodPlays(rec).filter(p => p.great && inVideo(p.end + (rec.offset_secs ?? 0)))
    .sort((a, b) => b.score - a.score).slice(0, TEASERS);
}
