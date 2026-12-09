import type { Shape } from "./link.ts";

const WIDTHS: Record<Shape, Record<number, number>> = {
  issue: { 390: 358, 1011: 699 },
  pull: { 390: 358, 1011: 627 },
  line: { 390: 318, 1011: 587 },
};
const PRIOR: Record<number, number> = { 390: 400, 1011: 337 };

const CARD_RADIUS = 6;

export const slot = ({ shape, card }: { shape: Shape; card: boolean }, view: number) => ({
  width: WIDTHS[shape][view]!,
  height: PRIOR[view]!,
  radius: card ? CARD_RADIUS : 0,
});
