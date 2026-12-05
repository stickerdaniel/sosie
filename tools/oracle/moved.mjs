import { existsSync, readFileSync } from "node:fs";

export function moved(dir, key, field, got) {
  const path = `${dir}/${key}.json`;
  if (!existsSync(path)) return null;
  const want = JSON.parse(readFileSync(path, "utf8"))[field];
  if (!want || want.y === got.y) return null;
  const delta = got.y - want.y;
  return `${key} ${field}.y is ${got.y}, git has ${want.y} (${delta > 0 ? "+" : ""}${delta} px)`;
}
