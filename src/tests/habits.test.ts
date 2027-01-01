import { describe, expect, it } from "vitest";
import { reviewItems, topHabit, trackedGames, type GameMistakes } from "../habits";
import type { KeyMoment, Mistake, Recording } from "../recordings";

const death = (time: number) => ({ time, kind: "death", title: "Death", detail: "", ally: false }) as KeyMoment;
const mistake = (kind: string, time: number) => ({ kind, time, title: kind, detail: "", takeaway: "", severity: 1 }) as Mistake;
const recording = (over: Partial<Recording>): Recording => ({
  id: "1", path: "", created_at: 100, duration_secs: 1800, bytes: 0, offset_secs: 0, kept: false, interrupted: false, game_id: 1, champion_id: 1,
  queue: "", win: true, kills: 0, deaths: 0, assists: 0, moments: [], gold_timeline: [], mistakes: [], ...over,
});
const game = (game_id: number, ...kinds: string[]): GameMistakes => ({ game_id, timestamp: game_id, champion_id: 1, mistakes: kinds.map(kind => ({ kind, time: 1 })) });

describe("reviewItems", () => {
  it("shows a little before and after, in video time", () => {
    expect(reviewItems(recording({ offset_secs: -28, moments: [death(300)] }), "bad")).toMatchObject([{ time: 300, from: 262, to: 277 }]);
  });
  it("lists a death that is also a mistake once, and joins what overlaps", () => {
    expect(reviewItems(recording({ moments: [death(300)], mistakes: [mistake("unspent_gold", 300)] }), "bad")).toHaveLength(1);
    expect(reviewItems(recording({ moments: [death(300), death(310)] }), "bad")).toMatchObject([{ from: 290, to: 315 }]);
  });
  it("leaves out what was not recorded, and what cannot be seen", () => {
    expect(reviewItems(recording({ offset_secs: -60, moments: [death(30), death(5000)], mistakes: [mistake("no_vision", 600)] }), "bad")).toEqual([]);
  });
});

describe("habits", () => {
  it("needs three of at least five games", () => {
    const clean = [game(1), game(2), game(3)];
    expect(topHabit([...clean, game(4, "quick_death"), game(5, "quick_death")])).toBeNull();
    expect(topHabit([game(4, "quick_death"), game(5, "quick_death"), game(6, "quick_death"), game(7)])).toBeNull();
    expect(topHabit([...clean, game(4, "quick_death"), game(5, "quick_death"), game(6, "quick_death")])).toMatchObject({ kind: "quick_death", of: 6 });
  });
  it("adds older recordings once, and no interrupted ones", () => {
    const recordings = [recording({ game_id: 1 }), recording({ game_id: 2 }), recording({ game_id: 3, interrupted: true })];
    expect(trackedGames([game(1)], recordings, () => true).map(g => g.game_id).sort()).toEqual([1, 2]);
  });
});
