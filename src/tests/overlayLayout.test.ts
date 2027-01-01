import { expect, it } from "vitest";
import { overlayLayout } from "../overlayLayout";

it("keeps one column while it fits", () => {
  expect(overlayLayout([200, 200], 1, 1512, 982)).toMatchObject({ scale: 1, columns: 1 });
});
it("never gets taller or wider than the screen", () => {
  for (const cards of [[300], [300, 300, 300, 300], [900, 100], Array(12).fill(150)])
    for (const scale of [0.6, 1, 1.5, 2])
      for (const [w, h] of [[1280, 720], [1512, 982], [3024, 1964]]) {
        const l = overlayLayout(cards, scale, w, h);
        expect(l.height * l.scale).toBeLessThanOrEqual(h + 0.01);
        expect((l.columns === 2 ? 688 : 340) * l.scale).toBeLessThanOrEqual(w + 0.01);
        expect(l.scale).toBeLessThanOrEqual(scale);
      }
});
