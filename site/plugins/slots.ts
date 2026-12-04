import { readFileSync } from "node:fs";
import { join } from "node:path";
import { FORMATS, name, slots } from "../../tools/slots.mjs";

export type Theme = "light" | "dark";
export type Image = { theme: Theme; png: string; webp: string; width: number; height: number };

export type Slot = { id: string; images: Record<number, Record<Theme, Image>> };

export const RENDERS_OUT = "renders";
const DENSITY = 2;

function image(renders: string, id: string, width: number, theme: Theme): Image {
  const file = join(renders, name(id, width, theme, "png"));
  const png = readFileSync(file);
  if (png.toString("latin1", 12, 16) !== "IHDR") throw new Error(`${file}: not a PNG`);
  const src = (format: (typeof FORMATS)[number]) => `/${RENDERS_OUT}/${name(id, width, theme, format)}`;
  return { theme, png: src("png"), webp: src("webp"), width: png.readUInt32BE(16) / DENSITY, height: png.readUInt32BE(20) / DENSITY };
}

export function slotData(root: string, renders: string): Slot[] {
  return slots(root).map((slot) => ({
    id: slot.id,
    images: Object.fromEntries(slot.widths.map((width) => [width, { light: image(renders, slot.id, width, "light"), dark: image(renders, slot.id, width, "dark") }])),
  }));
}

export function ogImage(renders: string) {
  const { png, width, height } = image(renders, "hero", 1011, "light");
  return { path: png, width: width * DENSITY, height: height * DENSITY };
}

export function hero(root: string) {
  const slot = slots(root).find((s) => s.id === "hero");
  if (!slot?.fixture) throw new Error("site/renders.json: no hero slot with a fixture");
  const { comment } = JSON.parse(readFileSync(join(root, "tests/fixtures/github/review", `${slot.fixture}.json`), "utf8"));
  return { url: comment.url as string, path: comment.path as string };
}
