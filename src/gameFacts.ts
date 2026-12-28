// What the match history leaves out about each of your games: lane opponent,
// items and your place among the players. The scoreboards come from the client,
// once per game, and are kept for when it is not running.
//
// App.tsx and this file import from each other: use nothing from there while
// the module loads.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { loadChampionData, postGameOpponent, rankPostGame, settleRoles, type PostGameStats } from "./App";
import type { Tier } from "./benchmarks";

export interface GameFacts {
  /** Place among `players`, from 1. */
  rank: number;
  players: number;
  mvp: boolean;
  /** Champion in your role on the other team; 0 in modes without lanes. */
  opponent: number;
  items: number[];
}

/** Bump it when the ranking changes. */
const KEY = "fogchamp.games.v1";
const KEEP = 120;
/** Keyed by game and rank: the ranking uses the norms of the player's rank. */
const facts = new Map<string, GameFacts>((() => {
  try { return JSON.parse(localStorage.getItem(KEY) ?? "[]") as [string, GameFacts][]; } catch { return []; }
})());
/** Asked for already, so two lists on screen do not both fetch it. */
const asked = new Map<string, Promise<void>>();

async function load(id: number, tier: Tier) {
  const stats = await invoke<PostGameStats | null>("get_match_scoreboard", { gameId: id });
  if (!stats) return;
  await loadChampionData();
  const settled = settleRoles(stats);
  const scores = rankPostGame(settled, tier);
  const mine = [...scores].find(([p]) => p.is_local);
  if (!mine) return;
  const [me, score] = mine;
  facts.set(`${id}:${tier}`, {
    rank: score.rank, players: scores.size, mvp: !!score.mvp,
    opponent: postGameOpponent(settled, me)?.champion_id ?? 0, items: me.items.slice(0, 6).filter(i => i > 0),
  });
  try { localStorage.setItem(KEY, JSON.stringify([...facts].slice(-KEEP))); } catch { /* only for next time */ }
}

/** Fills in one game after the other. `offline`: the client is not running. */
export function useGameFacts(ids: number[], tier: Tier, offline: boolean): (id: number) => GameFacts | undefined {
  const [, refresh] = useState(0);
  const key = ids.join(",");
  useEffect(() => {
    if (offline) return;
    let gone = false;
    (async () => {
      for (const id of ids) {
        if (gone) return;
        const k = `${id}:${tier}`;
        if (facts.has(k)) continue;
        let job = asked.get(k);
        if (!job) { job = load(id, tier).catch(() => { /* the row does without it */ }).finally(() => asked.delete(k)); asked.set(k, job); }
        await job;
        if (!gone && facts.has(k)) refresh(n => n + 1);
      }
    })();
    return () => { gone = true; };
  }, [key, tier, offline]); // eslint-disable-line
  return id => facts.get(`${id}:${tier}`);
}
