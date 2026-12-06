import { readFileSync, readdirSync } from "node:fs";
import { join, relative } from "node:path";
import { inflateSync } from "node:zlib";
import { pathToFileURL } from "node:url";

const DPR = 2;
const SIGNATURE = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

export function decodePng(bytes) {
  if (!bytes.subarray(0, 8).equals(SIGNATURE)) throw new Error("not a PNG");
  let width = 0;
  let height = 0;
  const idat = [];
  for (let at = 8; at < bytes.length; ) {
    const length = bytes.readUInt32BE(at);
    const type = bytes.toString("latin1", at + 4, at + 8);
    const data = bytes.subarray(at + 8, at + 8 + length);
    if (type === "IHDR") {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      const [depth, color, , , interlace] = data.subarray(8);
      if (depth !== 8 || color !== 6 || interlace !== 0) throw new Error(`PNG is not 8-bit RGBA without interlace (depth ${depth}, color ${color}, interlace ${interlace})`);
    } else if (type === "IDAT") idat.push(data);
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * 4;
  const rgba = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= 4 ? rgba[y * stride + x - 4] : 0;
      const b = y > 0 ? rgba[(y - 1) * stride + x] : 0;
      const c = x >= 4 && y > 0 ? rgba[(y - 1) * stride + x - 4] : 0;
      const p = a + b - c;
      const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
      const predictor = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter];
      if (predictor === undefined) throw new Error(`PNG row ${y} has filter ${filter}`);
      rgba[y * stride + x] = (line[x] + predictor) & 255;
    }
  }
  return { width, height, rgba };
}

export function maskOf(geometry, width, height) {
  const mask = new Uint8Array(width * height);
  for (const m of geometry.maskRects ?? geometry.masks ?? []) {
    const x0 = Math.max(0, Math.floor(m.x * DPR));
    const y0 = Math.max(0, Math.floor(m.y * DPR));
    const x1 = Math.min(width, Math.ceil((m.x + m.w) * DPR));
    const y1 = Math.min(height, Math.ceil((m.y + m.h) * DPR));
    for (let y = y0; y < y1; y++) mask.fill(1, y * width + x0, y * width + x1);
  }
  return mask;
}

function pixelProblem(a, b, geometry) {
  const [pa, pb] = [decodePng(a), decodePng(b)];
  if (pa.width !== pb.width || pa.height !== pb.height) return `size ${pa.width}x${pa.height} vs ${pb.width}x${pb.height}`;
  const mask = maskOf(geometry, pa.width, pa.height);
  const outside = [];
  let inside = 0;
  for (let p = 0; p < mask.length; p++) {
    if (pa.rgba.readUInt32BE(p * 4) === pb.rgba.readUInt32BE(p * 4)) continue;
    if (mask[p]) inside++;
    else outside.push(p);
  }
  if (outside.length) {
    const first = outside[0];
    return `${outside.length} px differ outside the masks, first at device (${first % pa.width}, ${Math.floor(first / pa.width)})`;
  }
  return inside ? { inside } : null;
}

function files(root) {
  const out = [];
  for (const entry of readdirSync(root, { withFileTypes: true, recursive: true })) {
    const path = join(entry.parentPath, entry.name);
    if (entry.isFile() && entry.parentPath !== root && /\.(png|json)$/.test(entry.name)) out.push(relative(root, path));
  }
  return out.sort();
}

export function sameCapture(dirA, dirB) {
  const [listA, listB] = [files(dirA), files(dirB)];
  const problems = [];
  const masked = [];
  for (const path of listA.filter((p) => !listB.includes(p))) problems.push(`${path}: only in ${dirA}`);
  for (const path of listB.filter((p) => !listA.includes(p))) problems.push(`${path}: only in ${dirB}`);
  const both = new Set(listA.filter((p) => listB.includes(p)));
  for (const path of both) {
    const [a, b] = [readFileSync(join(dirA, path)), readFileSync(join(dirB, path))];
    if (a.equals(b)) continue;
    const geometry = path.replace(/\.png$/, ".json");
    if (!path.endsWith(".png") || !both.has(geometry) || !readFileSync(join(dirA, geometry)).equals(readFileSync(join(dirB, geometry)))) {
      problems.push(`${path}: bytes differ`);
      continue;
    }
    const result = pixelProblem(a, b, JSON.parse(readFileSync(join(dirA, geometry), "utf8")));
    if (typeof result === "string") problems.push(`${path}: ${result}`);
    else if (result) masked.push(`${path}: ${result.inside} px differ inside the masks`);
  }
  return { compared: both.size, masked, problems };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [dirA, dirB] = process.argv.slice(2);
  if (!dirA || !dirB) {
    console.error("usage: same-capture.mjs <capture-dir> <capture-dir>");
    process.exit(2);
  }
  const { compared, masked, problems } = sameCapture(dirA, dirB);
  for (const line of masked) console.log(line);
  for (const line of problems) console.error(line);
  console.log(`${compared} files compared, ${masked.length} differ only inside masks, ${problems.length} problems`);
  process.exit(problems.length ? 1 : 0);
}
