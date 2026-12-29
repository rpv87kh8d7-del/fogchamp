// The LP graph on Home: one line through the readings, a thin line where each
// division starts and a dashed one for the next promotion.
//
// App.tsx and this file import from each other: use nothing from there while
// the module loads.
import { useId, type PointerEvent } from "react";
import { absoluteLp, lpDay, lpRankLabel, LP_APEX, type LpEntry } from "./App";

const TIERS = ["Iron", "Bronze", "Silver", "Gold", "Platinum", "Emerald", "Diamond", "Master"];
const COLORS = ["#8b8580", "#b98060", "#aebac6", "#e0b85a", "#5fc3bd", "#45c98a", "#86a5ff", "#c98cf0"];
const tierOf = (v: number) => Math.min(TIERS.length - 1, Math.floor(v / 400));

/** What starts at this place on the ladder. */
function markName(v: number): string {
  if (v > LP_APEX) return `${v - LP_APEX} LP`;
  if (v === LP_APEX) return "Master";
  return `${TIERS[tierOf(v)]} ${["IV", "III", "II", "I"][(v % 400) / 100]}`;
}

/** The lowest and highest value shown, the division lines between them and
 *  which of those is the next promotion (none from Master up). */
export function lpScale(values: number[]): { lo: number; hi: number; marks: number[]; next: number | null } {
  const now = values[values.length - 1];
  const min = Math.min(...values), max = Math.max(...values);
  const next = now >= LP_APEX ? null : (Math.floor(now / 100) + 1) * 100;
  const top = Math.max(max, next ?? max);
  // Down to the start of the division when that is near, else just some air.
  const floor = Math.floor(min / 100) * 100;
  const air = Math.max(12, (top - min) * 0.1);
  const lo = min - floor <= Math.max(40, (top - min) * 0.15) ? floor : min - air;
  const hi = top + (top - lo) * 0.05;
  // Only what has room for its name: whole tiers first, then divisions.
  const gap = (hi - lo) * 0.13;
  const marks = next === null ? [] : [next];
  const step = max >= LP_APEX && max - min > 500 ? 500 : 100;
  const inside: number[] = [];
  for (let v = Math.ceil(lo / 100) * 100; v <= hi; v += 100) if (v <= LP_APEX || (v - LP_APEX) % step === 0) inside.push(v);
  for (const v of [...inside.filter(v => v % 400 === 0 && v <= LP_APEX), ...inside]) {
    if (marks.every(m => Math.abs(m - v) >= gap)) marks.push(v);
  }
  return { lo, hi, marks: marks.sort((a, b) => a - b), next };
}

/** A smooth line that never rises above or falls below its own points
 *  (Fritsch-Carlson), so a steady climb does not turn into steps. */
export function smoothPath(p: { x: number; y: number }[]): string {
  const f = (n: number) => n.toFixed(2);
  if (p.length === 0) return "";
  const slope = p.slice(1).map((q, i) => (q.y - p[i].y) / (q.x - p[i].x));
  const m = p.map((_, i) => {
    const a = slope[i - 1], b = slope[i];
    if (a === undefined) return b ?? 0;
    if (b === undefined) return a;
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
  });
  return p.reduce((d, q, i) => {
    if (i === 0) return `M${f(q.x)},${f(q.y)}`;
    const o = p[i - 1], h = (q.x - o.x) / 3;
    return `${d}C${f(o.x + h)},${f(o.y + m[i - 1] * h)} ${f(q.x - h)},${f(q.y - m[i] * h)} ${f(q.x)},${f(q.y)}`;
  }, "");
}

/** Fills the height it is given. `at` is the reading pointed at. */
export function LpLine({ history, at, onPoint, start }: {
  history: LpEntry[]; at: number | null; onPoint: (index: number | null) => void;
  /** What stands below the start of the line. */
  start: string;
}) {
  const id = useId();
  const values = history.map(h => absoluteLp(h.tier, h.rank, h.lp));
  const { lo, hi, marks, next } = lpScale(values);
  const y = (v: number) => (1 - (v - lo) / (hi - lo)) * 100;
  const x = (i: number) => values.length < 2 ? 100 : (i / (values.length - 1)) * 100;
  const line = smoothPath(values.map((v, i) => ({ x: x(i), y: y(v) })));
  const color = (v: number) => COLORS[tierOf(v)];
  // Each tier in its own colour, changing where the tier starts.
  const stops: { v: number; color: string }[] = [{ v: hi, color: color(hi) }];
  for (let t = tierOf(hi); t > tierOf(lo); t--) stops.push({ v: t * 400, color: COLORS[t] }, { v: t * 400, color: COLORS[t - 1] });
  stops.push({ v: lo, color: color(lo) });

  const last = history.length - 1;
  const shown = at ?? last;
  const point = (e: PointerEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    onPoint(Math.max(0, Math.min(last, Math.round(((e.clientX - r.left) / r.width) * last))));
  };
  return (
    <div className="lp-line" role="img"
      aria-label={`LP from ${lpRankLabel(history[0])} ${history[0].lp} LP on ${lpDay(history[0])} to ${lpRankLabel(history[last])} ${history[last].lp} LP now`}>
      <div className="lp-marks" aria-hidden="true">
        {/* The widest name gives the column its width. */}
        {marks.map(v => <i key={v}>{markName(v)}</i>)}
        {marks.map(v => <span key={v} className={v === next ? "is-next" : ""} style={{ top: `${y(v)}%` }}>{markName(v)}</span>)}
      </div>
      <div className="lp-plot" onPointerMove={last > 0 ? point : undefined} onPointerLeave={() => onPoint(null)}>
        {marks.map(v => <hr key={v} className={v === next ? "is-next" : ""} style={{ top: `${y(v)}%` }} />)}
        <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient id={`${id}c`} gradientUnits="userSpaceOnUse" x1="0" x2="0" y1="0" y2="100">
              {stops.map((s, i) => <stop key={i} offset={`${y(s.v).toFixed(2)}%`} stopColor={s.color} />)}
            </linearGradient>
            <linearGradient id={`${id}f`} gradientUnits="userSpaceOnUse" x1="0" x2="0" y1={y(Math.max(...values)).toFixed(2)} y2="100">
              <stop offset="0" stopColor="#fff" stopOpacity=".26" /><stop offset="1" stopColor="#fff" stopOpacity="0" />
            </linearGradient>
            <mask id={`${id}m`} maskUnits="userSpaceOnUse" x="0" y="0" width="100" height="100"><rect width="100" height="100" fill={`url(#${id}f)`} /></mask>
          </defs>
          {last > 0 && <path d={`${line}V100H0Z`} fill={`url(#${id}c)`} mask={`url(#${id}m)`} />}
          <path className={`lp-path ${values.length > 80 ? "is-dense" : ""}`} d={line} stroke={`url(#${id}c)`} vectorEffect="non-scaling-stroke" />
        </svg>
        {at !== null && <b className="lp-cursor" style={{ left: `${x(at)}%` }} />}
        <span className="lp-now" style={{ left: `${x(shown)}%`, top: `${y(values[shown])}%`, color: color(values[shown]) }} />
        <div className="lp-axis" aria-hidden="true"><span>{last > 0 && start}</span><span>Now</span></div>
      </div>
    </div>
  );
}
