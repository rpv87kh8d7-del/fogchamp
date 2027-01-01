import { describe, expect, it } from "vitest";
import type { LpEntry, MatchHistoryEntry } from "../App";
import { isApex, lpChange } from "../lp";

const MIN = 60_000;
const at = (minute: number, tier: string, rank: string, lp: number, game_id?: number): LpEntry => ({ timestamp: minute * MIN, tier, rank, lp, game_id });
/** A half-hour game that starts at `minute`. */
const game = (game_id: number, minute: number, queue_id = 420): MatchHistoryEntry => ({
  game_id, queue_id, champion_id: 1, game_mode: "CLASSIC", win: true, kills: 0, deaths: 0, assists: 0, duration_secs: 1800,
  timestamp: minute * MIN, cs: 0, vision_score: 0, gold_earned: 0, total_damage: 0,
});

describe("lpChange", () => {
  it("uses the reading taken after the game", () => {
    expect(lpChange(7, true, [at(0, "GOLD", "III", 70), at(40, "GOLD", "III", 91, 7)], [])).toMatchObject({ delta: 21, move: null });
  });
  it("counts across a promotion, a demotion and a new tier", () => {
    expect(lpChange(7, true, [at(0, "GOLD", "III", 91), at(40, "GOLD", "II", 14, 7)], [])).toMatchObject({ delta: 23, move: "promoted" });
    expect(lpChange(7, false, [at(0, "GOLD", "IV", 5), at(40, "SILVER", "I", 80, 7)], [])).toMatchObject({ delta: -25, move: "demoted" });
  });
  it("keeps Master and up on one ladder", () => {
    expect(lpChange(7, true, [at(0, "MASTER", "I", 190), at(40, "GRANDMASTER", "I", 212, 7)], [])).toMatchObject({ delta: 22, move: "promoted" });
    expect(isApex("master")).toBe(true);
    expect(isApex("DIAMOND")).toBe(false);
  });
  it("takes a reading without a game only when one ranked game fits", () => {
    const readings = [at(0, "GOLD", "III", 50), at(100, "GOLD", "III", 70)];
    expect(lpChange(7, true, readings, [game(7, 10), game(8, 50, 450)])?.delta).toBe(20);
    expect(lpChange(7, true, readings, [game(7, 10), game(8, 50)])).toBeNull();
  });
  it("says nothing when the LP went the other way, or is unknown", () => {
    expect(lpChange(7, true, [at(0, "GOLD", "III", 50), at(40, "GOLD", "III", 45, 7)], [])).toBeNull();
    expect(lpChange(7, true, [at(40, "GOLD", "III", 45, 7)], [])).toBeNull();
    expect(lpChange(7, true, [], [])).toBeNull();
  });
});
