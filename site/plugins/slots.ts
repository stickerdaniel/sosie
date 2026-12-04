import { readFileSync } from "node:fs";
import { join } from "node:path";
import { name, slots } from "../../tools/slots.mjs";

export type Theme = "light" | "dark";
export type Image = { theme: Theme; src: string; width: number; height: number; bytes: number };

export type Slot = { id: string; images: Record<number, Record<Theme, Image>> };

export const RENDERS_OUT = "renders";

function size(file: string, src: string, theme: Theme): Image {
  const png = readFileSync(file);
  if (png.toString("latin1", 12, 16) !== "IHDR") throw new Error(`${file}: not a PNG`);
  return { theme, src, width: png.readUInt32BE(16) / 2, height: png.readUInt32BE(20) / 2, bytes: png.length };
}

export function slotData(root: string, renders: string): Slot[] {
  return slots(root).map((slot) => {
    const image = (width: number, theme: Theme) => size(join(renders, name(slot.id, width, theme)), `/${RENDERS_OUT}/${name(slot.id, width, theme)}`, theme);
    return { id: slot.id, images: Object.fromEntries(slot.widths.map((width) => [width, { light: image(width, "light"), dark: image(width, "dark") }])) };
  });
}

export function hero(root: string) {
  const slot = slots(root).find((s) => s.id === "hero");
  if (!slot?.fixture) throw new Error("site/renders.json: no hero slot with a fixture");
  const { comment } = JSON.parse(readFileSync(join(root, "tests/fixtures/github/review", `${slot.fixture}.json`), "utf8"));
  return { url: comment.url as string, path: comment.path as string };
}
