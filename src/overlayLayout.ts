// How the TAB overlay's cards fit the screen. An enlarged overlay is soon taller
// than a laptop's screen, so the cards then stand in two columns, and only if
// that is not enough does it become smaller than asked for.

export const OVERLAY_COLUMN = 340;
export const OVERLAY_GAP = 8;

export interface OverlayLayout {
  scale: number;
  columns: 1 | 2;
  /** Of the tallest column, before scaling. */
  height: number;
}

/** A single column may be this much smaller than asked for before there are two. */
const CLOSE_ENOUGH = 0.88;

const stack = (cards: number[]) => cards.reduce((sum, h) => sum + h, 0) + OVERLAY_GAP * Math.max(0, cards.length - 1);

/** `cards`: their heights in order, before scaling. `width` and `height`: the
 *  room on the screen. */
export function overlayLayout(cards: number[], scale: number, width: number, height: number): OverlayLayout {
  const one = stack(cards);
  if (one * scale <= height || cards.length < 2) return { scale: Math.min(scale, height / Math.max(1, one)), columns: 1, height: one };
  const single = height / one;
  // The split, in order, whose taller side is lowest.
  let two = one;
  for (let i = 1; i < cards.length; i++) two = Math.min(two, Math.max(stack(cards.slice(0, i)), stack(cards.slice(i))));
  const double = Math.min(scale, height / two, width / (OVERLAY_COLUMN * 2 + OVERLAY_GAP));
  return single >= scale * CLOSE_ENOUGH || single >= double
    ? { scale: single, columns: 1, height: one }
    : { scale: double, columns: 2, height: two };
}
