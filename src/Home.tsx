// The home screen between games: one goal, your LP, what to play, the mistake that
// keeps coming back, the last few games, and what is below your rank's average.
// All champions and the tips open on a click; the rest is on Match history.
//
// App.tsx imports this file and this file imports from App.tsx: fine as long
// as nothing from there is used while the module loads.
import { useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ChampionIcon, ChampionNameLabel, GoalEditor, GOAL_METRICS, GOAL_QUEUES, analyzeChampionPool,
  formatGoalValue, isPractice, ordinal, roleName, suggestGoalTarget, timeAgo,
  type GameGoal, type GoalMetric, type GoalOutcome, type LpEntry, type MatchHistoryEntry,
  ChampionPool, RankEmblem, RankGaps, lpDay, lpDiff, lpRankLabel,
} from "./App";
import { queueLabel } from "./modes";
import type { Tier } from "./benchmarks";
import { useGameFacts } from "./gameFacts";
import { LpLine } from "./LpLine";
import { Segmented } from "./ui";
import { WATCHABLE, reviewItems, reviewSecs, topHabit, type GameMistakes, type ReviewItem, type ReviewShow } from "./habits";
import { PlayIcon, fmtClock, type Recording } from "./recordings";
import "./home.css";

const BARS = 10;
const RECENT = 5;

const countsForGoal = (m: MatchHistoryEntry) => GOAL_QUEUES.includes(m.queue_id) && m.duration_secs > 300 && !isPractice(m);

/** What a game scored on the goal's metric, or null when it is not known. */
function goalValue(metric: GoalMetric, m: MatchHistoryEntry, outcomes: GoalOutcome[], tracked: GameMistakes[]): number | null {
  const mins = m.duration_secs / 60;
  if (!countsForGoal(m)) return null;
  switch (metric) {
    case "deaths": return m.deaths;
    case "cs_min": return m.cs / mins;
    case "vision_min": return m.vision_score / mins;
    case "unspent_gold": {
      const game = tracked.find(g => g.game_id === m.game_id);
      return game ? game.mistakes.filter(x => x.kind === "unspent_gold").length : null;
    }
    // Not in the match history: only for games played with this goal.
    default: return outcomes.find(o => o.game_id === m.game_id && o.metric === metric)?.value ?? null;
  }
}

function meets(goal: GameGoal, value: number): boolean {
  const spec = GOAL_METRICS[goal.metric];
  const shown = Number(value.toFixed(spec.decimals));
  return spec.atMost ? shown <= goal.target : shown >= goal.target;
}

function goalTitle({ metric, target }: GameGoal): string {
  const t = formatGoalValue(metric, target);
  switch (metric) {
    case "deaths": return target === 0 ? "Don't die" : target === 1 ? "Die once at most" : `Die ${t} times or fewer`;
    case "unspent_gold": return target === 0 ? "Never die with over 1,300 gold"
      : `Die with over 1,300 gold ${target === 1 ? "once" : `${t} times`} at most`;
    case "cs_min": return `Reach ${t} CS per minute`;
    case "vision_min": return `Reach ${t} vision score per minute`;
    case "kp": return `Take part in ${t} of your team's kills`;
    case "damage_share": return `Deal ${t} of your team's damage`;
  }
}

/** Tallest bar and the least one can be, so its number always fits. */
const BAR_MAX = 132;
const BAR_MIN = 26;

function GoalBars({ goal, values }: { goal: GameGoal; values: number[] }) {
  const top = Math.max(goal.target, ...values) || 1;
  const height = (v: number) => BAR_MIN + (v / top) * (BAR_MAX - BAR_MIN);
  const label = (v: number) => formatGoalValue(goal.metric, v);
  return (
    <div>
      <div className="home-bars" role="img"
        aria-label={`${GOAL_METRICS[goal.metric].label} in your last ${values.length} games, oldest first: ${values.map(label).join(", ")}. The goal is ${label(goal.target)}.`}>
        {values.map((v, i) => (
          <div key={i} className={`home-bar ${meets(goal, v) ? "is-met" : ""}`} style={{ height: height(v) }}><span>{label(v)}</span></div>
        ))}
        <div className="home-bars-goal" style={{ bottom: height(goal.target) }}><span>Goal {label(goal.target)}</span></div>
      </div>
      <div className="home-bars-axis"><span>{values.length} games ago</span><span>Last game</span></div>
    </div>
  );
}

function NextGoal({ goal, outcomes, history, tracked, tier, editing, onEditing }: {
  goal: GameGoal | null; outcomes: GoalOutcome[]; history: MatchHistoryEntry[]; tracked: GameMistakes[];
  tier: Tier; editing: boolean; onEditing: (on: boolean) => void;
}) {
  const values = useMemo(() => {
    if (!goal) return [];
    return history.map(m => goalValue(goal.metric, m, outcomes, tracked)).filter((v): v is number => v !== null).slice(0, BARS).reverse();
  }, [goal, history, outcomes, tracked]);
  const met = goal ? values.filter(v => meets(goal, v)).length : 0;
  const average = values.reduce((sum, v) => sum + v, 0) / (values.length || 1);
  const open = editing || !goal;
  return (
    <section className="home-card home-goal" aria-label="Goal for your next game">
      <div className="home-goal-head">
        <div>
          <div className="home-eyebrow">Goal for your next game</div>
          <h1>{goal ? goalTitle(goal) : "Pick one thing to work on"}</h1>
          <p>{!goal ? "Each ranked or normal game is checked against it."
            : values.length === 0 ? "Your next game is the first one checked against it."
            : `You managed it in ${met} of your last ${values.length} ${values.length === 1 ? "game" : "games"}${values.length > 1 ? `. Your average is ${GOAL_METRICS[goal.metric].percent ? formatGoalValue(goal.metric, average) : average.toFixed(Math.max(1, GOAL_METRICS[goal.metric].decimals))}` : ""}.`}</p>
        </div>
        {goal && !editing && <button type="button" className="q-btn q-btn-secondary" onClick={() => onEditing(true)}>Change goal</button>}
      </div>
      {open ? (
        <GoalEditor key={goal ? `${goal.metric}-${goal.target}` : "new"} goal={goal} outcomes={outcomes} history={history}
          tier={tier} onDone={() => onEditing(false)} cancellable={!!goal} />
      ) : goal && values.length > 0 && <GoalBars goal={goal} values={values} />}
    </section>
  );
}

/** `row`: one slim row, when the LP graph has the place beside the goal. */
function PlayThese({ history, row, onAll }: { history: MatchHistoryEntry[]; row: boolean; onAll?: () => void }) {
  // Without enough games on a champion to judge it, these are only listed.
  const [judged, picks] = useMemo(() => {
    const pool = analyzeChampionPool(history)[0];
    if (pool) {
      const by = (v: "core" | "practice") => pool.champs.filter(c => c.verdict === v).sort((a, b) => b.score - a.score);
      const good = [
        ...by("core").map((c, i) => ({ ...c, why: i === 0 ? `Your strongest ${roleName(pool.role)} pick` : "Above your own average" })),
        ...by("practice").map(c => ({ ...c, why: "Promising so far" })),
      ];
      const rest = pool.champs.filter(c => c.verdict === null).map(c => ({ ...c, why: "" }));
      return good.length > 0 ? [true, good.slice(0, 3)] as const : [false, rest.slice(0, 3)] as const;
    }
    const by = new Map<number, { id: number; games: number; wins: number; why: string }>();
    for (const m of history.filter(countsForGoal)) {
      const c = by.get(m.champion_id) ?? { id: m.champion_id, games: 0, wins: 0, why: "" };
      by.set(m.champion_id, { ...c, games: c.games + 1, wins: c.wins + (m.win ? 1 : 0) });
    }
    return [false, [...by.values()].sort((a, b) => b.games - a.games).slice(0, 3)] as const;
  }, [history]);
  if (picks.length === 0) return null;
  const all = onAll && <button type="button" className="home-link" onClick={onAll}>All champions</button>;
  if (row) return (
    <section className="home-card home-picks-row">
      <h2>{judged ? "Play one of these" : "Your most played"}</h2>
      {picks.map(c => (
        <div key={c.id} className="home-pick-slim">
          <ChampionIcon championId={c.id} size={40} />
          <div>
            <div className="home-strong"><ChampionNameLabel championId={c.id} fallback="..." /></div>
            <div className="home-sub">{Math.round((c.wins / c.games) * 100)}% in {c.games} {c.games === 1 ? "game" : "games"}</div>
            {c.why && <div className="home-sub">{c.why}</div>}
          </div>
        </div>
      ))}
      {all}
    </section>
  );
  return (
    <section className="home-card home-picks">
      <h2>{judged ? "Play one of these" : "Your most played"}</h2>
      {!judged && <p className="home-sub">Too few games on each to recommend one yet.</p>}
      {picks.map(c => (
        <div key={c.id} className="home-pick">
          <ChampionIcon championId={c.id} size={48} />
          <div className="home-grow">
            <div className="home-strong"><ChampionNameLabel championId={c.id} fallback="..." /></div>
            {c.why && <div className="home-sub">{c.why}</div>}
          </div>
          <div className="home-pick-rate">
            <strong>{Math.round((c.wins / c.games) * 100)}%</strong>
            <span className="home-sub">{c.games} {c.games === 1 ? "game" : "games"}</span>
          </div>
        </div>
      ))}
      {all}
    </section>
  );
}

const DAY_MS = 86400e3;
const LP_PERIODS = {
  day: { ms: DAY_MS, label: "24h", title: "Last 24 hours", text: "in the last 24 hours", start: "24 hours ago" },
  week: { ms: 7 * DAY_MS, label: "1W", title: "Last week", text: "in the last week", start: "1 week ago" },
  month: { ms: 30 * DAY_MS, label: "1M", title: "Last month", text: "in the last month", start: "1 month ago" },
  all: { ms: Infinity, label: "All", title: "Everything the app has recorded", text: "", start: "" },
} as const;
type LpPeriod = keyof typeof LP_PERIODS;
const LP_PERIOD_KEY = "fogchamp.lp.period";
const savedPeriod = (): LpPeriod => {
  try { const p = localStorage.getItem(LP_PERIOD_KEY); return p && p in LP_PERIODS ? p as LpPeriod : "all"; } catch { return "all"; }
};

/** Where the readings from `since` on start: at the one before them, so the
 *  first game counts too. `cut`: there is such an earlier one. */
function lpWindow(history: LpEntry[], since: number): { from: number; cut: boolean } {
  const i = history.findIndex(e => e.timestamp >= since);
  return i === 0 ? { from: 0, cut: false } : { from: (i < 0 ? history.length : i) - 1, cut: true };
}

/** "at 14:32" for today, else "on 27 Dec". */
function lpWhen(e: LpEntry): string {
  const d = new Date(e.timestamp);
  return d.toDateString() === new Date().toDateString()
    ? `at ${d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}` : `on ${lpDay(e)}`;
}

function LpCard({ history }: { history: LpEntry[] }) {
  const [period, setPeriod] = useState(savedPeriod);
  // While you point at the graph, the text above it is about that reading.
  const [pointed, setPointed] = useState<number | null>(null);
  const { ms, text, start } = LP_PERIODS[period];
  const { from, cut } = lpWindow(history, Date.now() - ms);
  const readings = history.slice(from);
  const at = pointed !== null && pointed < readings.length ? pointed : null;
  const shown = readings[at ?? readings.length - 1];
  const before = at === null ? readings[0] : history[from + at - 1];
  const diff = before ? lpDiff([before, shown]) : null;
  const pick = (p: LpPeriod) => {
    setPeriod(p);
    setPointed(null);
    try { localStorage.setItem(LP_PERIOD_KEY, p); } catch { /* only not remembered */ }
  };
  return (
    <section className="home-card home-lp" aria-label="LP progress">
      <div className="home-lp-head">
        <h2>LP progress</h2>
        {history.length > 1 && (
          <Segmented size="sm" label="Period" value={period} onChange={pick}
            options={(Object.keys(LP_PERIODS) as LpPeriod[]).map(p => ({ value: p, label: LP_PERIODS[p].label, title: LP_PERIODS[p].title }))} />
        )}
      </div>
      <div className="home-lp-rank"><RankEmblem rank={shown.tier} size={42} />{lpRankLabel(shown)}<span>{shown.lp} LP</span></div>
      {history.length < 2 ? <p className="home-sub">The line starts with your next ranked solo game.</p>
        : readings.length < 2 ? <p className="home-sub">No ranked solo games {text}.</p> : (
        <div className="home-sub">
          {diff !== null && diff !== 0 && <><strong className={`lp-diff ${diff > 0 ? "is-up" : "is-down"}`}>{diff > 0 ? "+" : "−"}{Math.abs(diff)} LP</strong>{" "}</>}
          {at !== null ? (diff ? lpWhen(shown) : lpDay(shown))
            : cut ? `${diff === 0 ? "No change " : ""}${text}` : `${diff === 0 ? "Same as" : "since"} ${lpDay(history[0])}`}
        </div>
      )}
      <LpLine history={readings} at={at} onPoint={setPointed} start={cut ? start : lpDay(readings[0])} />
    </section>
  );
}

const HABITS: Record<string, { title: string; text: string; goal: GoalMetric }> = {
  unspent_gold: { title: "You die with gold you could have spent", text: "You were holding over 1,300 each time. Recall when you can afford your next item.", goal: "unspent_gold" },
  quick_death: { title: "You die again right after coming back", text: "Each time it was within a minute of respawning. Join your team or a safe wave first.", goal: "deaths" },
  early_death: { title: "You die in the first three minutes", text: "Give up the first few minions if you have to. Your lane is easier from level 3.", goal: "deaths" },
  cs_gap: { title: "You leave your lane waves too long", text: "Each time you went two minutes or more without a last hit before 14:00.", goal: "cs_min" },
  no_vision: { title: "You stop warding late in the game", text: "After 20:00 you had no ward up for eight minutes or more.", goal: "vision_min" },
};

function HabitCard({ tracked, recordings, goal, outcomes, history, tier, onReview }: {
  tracked: GameMistakes[]; recordings: Recording[]; goal: GameGoal | null; outcomes: GoalOutcome[];
  history: MatchHistoryEntry[]; tier: Tier; onReview: (title: string, items: ReviewItem[], show?: ReviewShow) => void;
}) {
  const habit = useMemo(() => topHabit(tracked), [tracked]);
  const items = useMemo(() => {
    if (!habit || !WATCHABLE.has(habit.kind)) return [];
    return habit.games.flatMap(g => {
      const rec = recordings.find(r => r.game_id === g.game_id);
      return rec ? reviewItems(rec, "bad", habit.kind) : [];
    });
  }, [habit, recordings]);
  if (!habit) return null;
  // Older ones may no longer have a recording.
  const complete = habit.games.every(g => recordings.some(r => r.game_id === g.game_id));
  const text = HABITS[habit.kind];
  const adopt = () => {
    invoke("set_game_goal", { metric: text.goal, target: suggestGoalTarget(text.goal, history, tier, outcomes).target }).catch(() => {});
  };
  return (
    <section className="home-card home-habit" aria-label="Your most common mistake">
      <div className="home-habit-count">{habit.games.length}<span> of {habit.of}</span></div>
      <div className="home-grow home-habit-text">
        <h2>{text.title}</h2>
        <p>{text.text}</p>
      </div>
      <div className="home-habit-actions">
        {goal?.metric !== text.goal && <button type="button" className="q-btn q-btn-secondary" onClick={adopt}>Make it my goal</button>}
        {items.length > 0 && (
          <button type="button" className="q-btn q-btn-primary" onClick={() => onReview(text.title, items)}>
            <PlayIcon />{!complete ? `Watch ${items.length} of them` : items.length === 1 ? "Watch it" : `Watch all ${items.length}`} ({fmtClock(reviewSecs(items))})
          </button>
        )}
      </div>
    </section>
  );
}

/** Today's games in one row; nothing before the first one. */
function Today({ history, lp }: { history: MatchHistoryEntry[]; lp: LpEntry[] }) {
  const midnight = new Date().setHours(0, 0, 0, 0);
  const games = history.filter(m => m.timestamp >= midnight && m.duration_secs > 60);
  if (games.length === 0) return null;
  const wins = games.filter(m => m.win).length;
  const change = games.findIndex(m => m.win !== games[0].win);
  const streak = change < 0 ? games.length : change;
  const readings = lp.slice(lpWindow(lp, midnight).from);
  const lpToday = readings.length > 1 ? lpDiff(readings) : null;
  const kda = (m: MatchHistoryEntry) => (m.kills + m.assists) / Math.max(1, m.deaths);
  const best = games.reduce((a, b) => kda(b) > kda(a) ? b : a);
  const mins = Math.round(games.reduce((s, m) => s + m.duration_secs, 0) / 60);
  return (
    <section className="home-card home-today">
      <h2>Today</h2>
      <div>
        <div className="home-strong">{games.length} {games.length === 1 ? "game" : "games"}</div>
        <div className="home-sub">{mins >= 60 && `${Math.floor(mins / 60)}h `}{mins % 60}m played{mins > 300 && ", consider a break"}</div>
      </div>
      <div>
        <div className="home-strong">{wins}W {games.length - wins}L</div>
        <div className="home-sub">{streak > 1 && streak < games.length ? `${streak} ${games[0].win ? "wins" : "losses"} in a row` : `${Math.round((wins / games.length) * 100)}% won`}</div>
      </div>
      {lpToday !== null && (
        <div>
          <div className={`home-strong ${lpToday > 0 ? "is-up" : lpToday < 0 ? "is-down" : ""}`}>{lpToday > 0 ? "+" : lpToday < 0 ? "−" : ""}{Math.abs(lpToday)} LP</div>
          <div className="home-sub">ranked solo</div>
        </div>
      )}
      <div className="home-today-best">
        <ChampionIcon championId={best.champion_id} size={40} />
        <div>
          <div className="home-strong">{best.kills} / {best.deaths} / {best.assists}</div>
          <div className="home-sub">{games.length > 1 ? "best KDA" : "KDA"}</div>
        </div>
      </div>
    </section>
  );
}

function RecentGames({ offline, ownTier, history, goal, outcomes, tracked, recordingFor, onReview, onWatch, onAll }: {
  offline: boolean; ownTier: Tier; history: MatchHistoryEntry[]; goal: GameGoal | null; outcomes: GoalOutcome[]; tracked: GameMistakes[];
  recordingFor: (gameId: number) => Recording | undefined;
  onReview: (title: string, items: ReviewItem[], show?: ReviewShow) => void; onWatch: (rec: Recording) => void; onAll: () => void;
}) {
  const games = history.slice(0, RECENT);
  const facts = useGameFacts(history.map(m => m.game_id), RECENT, ownTier, offline);
  const place = (id: number) => { const f = facts(id); return f ? f.mvp ? "1st, MVP" : `${ordinal(f.rank)} of ${f.players}` : ""; };
  if (games.length === 0) return null;
  return (
    <section className="home-card home-recent">
      <div className="home-recent-head">
        <h2>Recent games</h2>
        <button type="button" className="home-link" onClick={onAll}>All games and recordings</button>
      </div>
      {games.map(m => {
        const rec = recordingFor(m.game_id);
        const items = rec ? reviewItems(rec) : [];
        const opponent = facts(m.game_id)?.opponent;
        const value = goal ? goalValue(goal.metric, m, outcomes, tracked) : null;
        const met = goal && value !== null ? meets(goal, value) : null;
        const open = () => invoke("view_match_details", { gameId: m.game_id }).catch(() => {});
        return (
          <div key={m.game_id} className="home-game">
            <button type="button" className="home-game-open" onClick={open} disabled={offline}
              title={offline ? "The scoreboard needs the League client" : "Open the scoreboard"}>
              <ChampionIcon championId={m.champion_id} size={40} />
              <span className="home-game-name">
                <span className="home-strong"><ChampionNameLabel championId={m.champion_id} fallback="..." /></span>
                <span className="home-sub">{queueLabel(m.queue_id, m.game_mode)}, {timeAgo(m.timestamp)}</span>
              </span>
              <span className="home-game-vs">
                {!!opponent && <>vs <ChampionIcon championId={opponent} size={28} /><span><ChampionNameLabel championId={opponent} fallback="" /></span></>}
              </span>
              <span className={`home-game-result ${m.win ? "is-win" : "is-loss"}`}>{m.win ? "Win" : "Loss"}</span>
              <span className="home-game-kda">{m.kills} / {m.deaths} / {m.assists}</span>
              <span className="home-game-place">{place(m.game_id)}</span>
              <span className={`home-game-goal ${met ? "is-met" : ""}`}>{met === null ? "" : met ? "Goal met" : "Goal missed"}</span>
            </button>
            {rec ? (
              <button type="button" className="q-btn q-btn-secondary home-game-review"
                title={items.length > 0 ? "Plays only your good plays, deaths and mistakes" : "Watch the recording"}
                onClick={() => items.length > 0 ? onReview("Review", items, "all") : onWatch(rec)}>
                <PlayIcon />{items.length > 0 ? `Review ${fmtClock(reviewSecs(items))}` : "Watch"}
              </button>
            ) : <span className="home-game-review home-sub">Not recorded</span>}
          </div>
        );
      })}
    </section>
  );
}

export function Home({ offline, history, lp, goal, outcomes, tracked, tier, ownTier, recordings, recordingFor, onReview, onWatch, onAll }: {
  /** The client is not running: these are the last player's games. */
  offline: boolean;
  /** Your games, without the Practice Tool. */
  history: MatchHistoryEntry[];
  /** Rank readings, oldest first. */
  lp: LpEntry[];
  goal: GameGoal | null; outcomes: GoalOutcome[]; tracked: GameMistakes[]; tier: Tier; ownTier: Tier;
  recordings: Recording[]; recordingFor: (gameId: number) => Recording | undefined;
  onReview: (title: string, items: ReviewItem[], show?: ReviewShow) => void; onWatch: (rec: Recording) => void; onAll: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const [allChampions, setAllChampions] = useState(false);
  const ranked = lp.length > 0;
  const sorted = useMemo(() => [...history].sort((a, b) => b.timestamp - a.timestamp), [history]);
  const hasPool = useMemo(() => analyzeChampionPool(sorted).length > 0, [sorted]);
  const onAllChampions = hasPool && !allChampions ? () => setAllChampions(true) : undefined;
  return (
    <div className="home">
      <Today history={sorted} lp={lp} />
      <div className="home-top">
        <NextGoal goal={goal} outcomes={outcomes} history={sorted} tracked={tracked} tier={tier} editing={editing} onEditing={setEditing} />
        {ranked ? <LpCard history={lp} /> : <PlayThese history={sorted} row={false} onAll={onAllChampions} />}
      </div>
      {allChampions && hasPool ? <ChampionPool history={sorted} onClose={() => setAllChampions(false)} />
        : ranked && <PlayThese history={sorted} row onAll={onAllChampions} />}
      <HabitCard tracked={tracked} recordings={recordings} goal={goal} outcomes={outcomes} history={sorted} tier={tier} onReview={onReview} />
      <RecentGames offline={offline} ownTier={ownTier} history={sorted} goal={goal} outcomes={outcomes} tracked={tracked} recordingFor={recordingFor}
        onReview={onReview} onWatch={onWatch} onAll={onAll} />
      <RankGaps history={sorted} tier={tier} />
    </div>
  );
}


/** LP won or lost in the last seven days, or null without two readings. */
export function weekLp(history: LpEntry[]): number | null {
  if (history.length < 2) return null;
  const week = history.slice(lpWindow(history, Date.now() - LP_PERIODS.week.ms).from);
  return week.length < 2 ? null : lpDiff(week);
}
