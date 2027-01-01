import { expect, it } from "vitest";
import { settleTeam, type ChampionFacts } from "../roles";

const FACTS: Record<number, ChampionFacts> = {
  1: { roles: ["TOP"], range: 125 }, 2: { roles: ["JUNGLE"], range: 125 }, 3: { roles: ["MIDDLE"], range: 550 },
  4: { roles: ["BOTTOM"], range: 600 }, 5: { roles: ["UTILITY"], range: 500 }, 6: { roles: ["TOP"], range: 125 },
};
const settle = (team: [number, string][]) =>
  settleTeam(team.map(([champion_id, position]) => ({ champion_id, position })), id => FACTS[id]).map(p => p.position);

it("gives the missing role to the double it fits", () => {
  expect(settle([[1, "TOP"], [2, "JUNGLE"], [3, "MIDDLE"], [4, "TOP"], [5, "UTILITY"]])).toEqual(["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"]);
});
it("leaves a team that is right, a tie, and modes without lanes alone", () => {
  const right: [number, string][] = [[1, "TOP"], [2, "JUNGLE"], [3, "MIDDLE"], [4, "BOTTOM"], [5, "UTILITY"]];
  expect(settle(right)).toEqual(right.map(p => p[1]));
  expect(settle([[1, "TOP"], [2, "JUNGLE"], [3, "MIDDLE"], [6, "TOP"], [5, "UTILITY"]])).toEqual(["TOP", "JUNGLE", "MIDDLE", "TOP", "UTILITY"]);
  expect(settle([[1, ""], [2, ""], [3, ""], [4, ""], [5, ""]])).toEqual(["", "", "", "", ""]);
});
