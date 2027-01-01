import { expect, it } from "vitest";
import { modeGroup, queueLabel } from "../modes";

it("never shows a code name", () => {
  expect(queueLabel(2400, "KIWI")).toBe("ARAM: Mayhem");
  expect(queueLabel(0, "kiwi_jade")).toBe("ARAM: Mayhem");
  expect(queueLabel(420, "CLASSIC")).toBe("Ranked Solo");
  expect(queueLabel(99999, "BRAND_NEW")).toBe("Special mode");
  // It can carry the number of another queue.
  expect(queueLabel(420, "PRACTICETOOL")).toBe("Practice Tool");
});

it("groups the history", () => {
  const group = (queue_id: number, game_mode: string) => modeGroup({ queue_id, game_mode });
  expect([group(420, "CLASSIC"), group(440, "CLASSIC")]).toEqual(["ranked", "ranked"]);
  expect(group(480, "SWIFTPLAY")).toBe("normal");
  expect([group(450, "ARAM"), group(2400, "KIWI"), group(0, "KIWI_JADE")]).toEqual(["aram", "aram", "aram"]);
  expect(group(1700, "CHERRY")).toBeNull();
});
