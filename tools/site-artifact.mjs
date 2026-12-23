import { isUtf8 } from "node:buffer";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { brotliCompressSync, brotliDecompressSync, crc32, gunzipSync, inflateRawSync } from "node:zlib";

const MAX_BYTES = 1 << 30;
const SEGMENT = /^[A-Za-z0-9._@+~-]+$/;
const RESERVED = /^(functions|_worker\.js|_routes\.json)(\/|$)/;
const RUNTIME_FILES = new Set(["_worker.js", "_routes.json"]);
export const ROUTES = '{"version":1,"include":["/auth/*"],"exclude":[]}';
export const PACKED = "demo/sosie_web.";
export const MODULE = /^demo\/sosie_web\.[0-9a-f]{16}\.wasm$/;
const DECODE = { "": (bytes) => bytes, br: brotliDecompressSync, gzip: gunzipSync };
const MANIFEST_LINE = /^([0-9a-f]{64}) {2}(.+)$/;
const ALLOWED_FLAGS = 0x080e;
const UNIX = 3;
const TYPE = 0o170000;
const FILE = 0o100000;
const DIRECTORY = 0o040000;

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

function plainPath(path) {
  const segments = path.split("/");
  if (!segments.every((segment) => SEGMENT.test(segment) && segment !== "." && segment !== "..")) {
    throw new Error(`${JSON.stringify(path)}: not a relative path of plain segments`);
  }
  return path;
}

function entryKind(name, madeBy, attributes) {
  const directory = name.endsWith("/");
  if (madeBy >> 8 === UNIX) {
    const type = (attributes >>> 16) & TYPE;
    if (type !== (directory ? DIRECTORY : FILE)) {
      throw new Error(`${name}: mode ${(attributes >>> 16).toString(8)} is not a regular ${directory ? "directory" : "file"}`);
    }
  } else if (Boolean(attributes & 0x10) !== directory) {
    throw new Error(`${name}: DOS attributes disagree with the entry name`);
  }
  return directory ? "directory" : "file";
}

export function readZip(zip) {
  const end = zip.length - 22;
  if (end < 0 || zip.readUInt32LE(end) !== 0x06054b50) throw new Error("zip: no end record at the end of the archive");
  const count = zip.readUInt16LE(end + 10);
  const size = zip.readUInt32LE(end + 12);
  const start = zip.readUInt32LE(end + 16);
  if (zip.readUInt16LE(end + 4) || zip.readUInt16LE(end + 6) || zip.readUInt16LE(end + 8) !== count) {
    throw new Error("zip: multi-disk archive");
  }
  if (count === 0xffff || size === 0xffffffff || start === 0xffffffff) throw new Error("zip: ZIP64 is not supported");
  if (start + size !== end) throw new Error("zip: the central directory does not end at the end record");

  const entries = new Map();
  const regions = [];
  let total = 0;
  let at = start;
  for (let i = 0; i < count; i++) {
    if (at + 46 > end || zip.readUInt32LE(at) !== 0x02014b50) throw new Error(`zip: central entry ${i} is malformed`);
    const madeBy = zip.readUInt16LE(at + 4);
    const flags = zip.readUInt16LE(at + 8);
    const method = zip.readUInt16LE(at + 10);
    const crc = zip.readUInt32LE(at + 16);
    const packed = zip.readUInt32LE(at + 20);
    const unpacked = zip.readUInt32LE(at + 24);
    const nameLength = zip.readUInt16LE(at + 28);
    const next = at + 46 + nameLength + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32);
    const attributes = zip.readUInt32LE(at + 38);
    const local = zip.readUInt32LE(at + 42);
    if (next > end) throw new Error(`zip: central entry ${i} runs past the central directory`);
    const name = zip.toString("latin1", at + 46, at + 46 + nameLength);
    at = next;

    const kind = entryKind(name, madeBy, attributes);
    const path = plainPath(kind === "directory" ? name.slice(0, -1) : name);
    if (entries.has(path)) throw new Error(`${name}: duplicate entry`);
    if (flags & ~ALLOWED_FLAGS) throw new Error(`${name}: unsupported flags ${flags.toString(16)}`);
    if (method !== 0 && method !== 8) throw new Error(`${name}: unsupported compression method ${method}`);
    if (kind === "directory" && (packed || unpacked)) throw new Error(`${name}: directory with content`);

    if (local + 30 > start || zip.readUInt32LE(local) !== 0x04034b50) throw new Error(`${name}: local header is malformed`);
    const localName = zip.readUInt16LE(local + 26);
    const data = local + 30 + localName + zip.readUInt16LE(local + 28);
    if (zip.toString("latin1", local + 30, local + 30 + localName) !== name) throw new Error(`${name}: local name differs`);
    const sizesInDescriptor = flags & 0x8;
    if (
      zip.readUInt16LE(local + 6) !== flags ||
      zip.readUInt16LE(local + 8) !== method ||
      (!sizesInDescriptor &&
        (zip.readUInt32LE(local + 14) !== crc || zip.readUInt32LE(local + 18) !== packed || zip.readUInt32LE(local + 22) !== unpacked))
    ) {
      throw new Error(`${name}: local header disagrees with the central directory`);
    }
    if (data + packed > start) throw new Error(`${name}: data runs into the central directory`);
    let stop = data + packed;
    if (sizesInDescriptor) {
      if (stop + 4 <= start && zip.readUInt32LE(stop) === 0x08074b50) stop += 4;
      if (stop + 12 > start || zip.readUInt32LE(stop) !== crc || zip.readUInt32LE(stop + 4) !== packed || zip.readUInt32LE(stop + 8) !== unpacked) {
        throw new Error(`${name}: data descriptor disagrees with the central directory`);
      }
      stop += 12;
    }
    regions.push([local, stop, name]);

    total += unpacked;
    if (total > MAX_BYTES) throw new Error(`zip: more than ${MAX_BYTES} bytes unpacked`);
    if (kind === "directory") {
      entries.set(path, null);
      continue;
    }
    const raw = zip.subarray(data, data + packed);
    const bytes = method === 0 ? raw : inflateRawSync(raw, { maxOutputLength: Math.max(unpacked, 1) });
    if (bytes.length !== unpacked) throw new Error(`${name}: ${bytes.length} bytes unpacked, ${unpacked} declared`);
    if (crc32(bytes) !== crc) throw new Error(`${name}: CRC-32 mismatch`);
    entries.set(path, bytes);
  }
  if (at !== end) throw new Error("zip: trailing bytes in the central directory");

  regions.sort((a, b) => a[0] - b[0]);
  for (let i = 1; i < regions.length; i++) {
    if (regions[i][0] < regions[i - 1][1]) throw new Error(`${regions[i][2]}: overlaps ${regions[i - 1][2]}`);
  }
  for (const [path, bytes] of entries) {
    if (bytes === null) continue;
    for (let cut = path.indexOf("/"); cut !== -1; cut = path.indexOf("/", cut + 1)) {
      if (entries.get(path.slice(0, cut))) throw new Error(`${path}: a parent is a file`);
    }
  }
  return entries;
}

export function readManifest(text) {
  const lines = text.split("\n");
  if (lines.pop() !== "") throw new Error("manifest.sha256: the last line has no newline");
  const listed = new Map();
  for (const line of lines) {
    const match = MANIFEST_LINE.exec(line);
    if (!match) throw new Error(`manifest.sha256: malformed line ${JSON.stringify(line)}`);
    const path = plainPath(match[2]);
    if (listed.has(path)) throw new Error(`manifest.sha256: ${path} listed twice`);
    listed.set(path, match[1]);
  }
  return listed;
}

export function validate(zip, digest) {
  if (!/^sha256:[0-9a-f]{64}$/.test(digest)) throw new Error(`expected digest ${JSON.stringify(digest)} is not sha256:<64 hex>`);
  const actual = `sha256:${sha256(zip)}`;
  if (actual !== digest) throw new Error(`archive digest ${actual} differs from the expected ${digest}`);

  const entries = readZip(zip);
  const files = new Map();
  let manifest;
  for (const [path, bytes] of entries) {
    if (path === "manifest.sha256" && bytes !== null) manifest = bytes;
    else if (path.startsWith("build/")) {
      if (bytes !== null) files.set(path.slice("build/".length), bytes);
    } else if (path !== "build" || bytes !== null) throw new Error(`${path}: unexpected top-level entry`);
  }
  if (!manifest) throw new Error("manifest.sha256 is missing");

  for (const [path, bytes] of entries) {
    const inner = path.slice("build/".length);
    if (path.startsWith("build/") && RESERVED.test(inner) && !(RUNTIME_FILES.has(inner) && bytes !== null)) {
      throw new Error(`${path}: Pages runtime entrypoint`);
    }
    if (/^build\/replay-test(\/|$)/.test(path)) throw new Error(`${path}: replay test build`);
    if (/^build\/(demo-test|demo\/faults)(\/|$)/.test(path)) throw new Error(`${path}: demo test fixture`);
    if (/^build\/(build-other|\.pages|\.pages-other)(\/|$)|^build\/bench-overlay\.js$/.test(path)) throw new Error(`${path}: test build of the other variant or a bench file`);
  }
  if (/\b(spec|calls)\(/.test(files.get("wasm/sosie_web.d.ts")?.toString("utf8") ?? "")) {
    throw new Error("build/wasm/sosie_web.d.ts: declares the replay test exports");
  }
  const listed = readManifest(manifest.toString("utf8"));
  for (const [path, hash] of listed) {
    const bytes = files.get(path);
    if (!bytes) throw new Error(`build/${path}: listed in manifest.sha256 but missing`);
    if (sha256(bytes) !== hash) throw new Error(`build/${path}: differs from manifest.sha256`);
  }
  for (const path of files.keys()) {
    if (!listed.has(path)) throw new Error(`build/${path}: not listed in manifest.sha256`);
  }
  for (const path of ["_headers", "index.html", "_worker.js", "_routes.json"]) {
    if (!files.has(path)) throw new Error(`build/${path} is missing`);
  }
  const worker = files.get("_worker.js");
  if (!(worker.length && isUtf8(worker))) throw new Error("build/_worker.js: empty or not UTF-8");
  if (files.get("_routes.json").toString("latin1") !== ROUTES) throw new Error(`build/_routes.json: differs from ${ROUTES}`);
  if (![...files.keys()].some((path) => /^wasm\/[^/]+\.wasm$/.test(path))) throw new Error("build/wasm/*.wasm is missing");
  return { files, manifest };
}

function packModule(files) {
  const found = [...files.keys()].filter((path) => path.startsWith(PACKED));
  if (found.length !== 1 || !MODULE.test(found[0])) {
    throw new Error(`build/: expected only the module ${PACKED}<hash>.wasm under the rule /${PACKED}*, found ${found.join(", ") || "nothing"}`);
  }
  if (files.get("_headers").includes(PACKED)) throw new Error(`build/_headers: already has a rule for ${PACKED}*`);
  files.set(found[0], brotliCompressSync(files.get(found[0])));
  files.set("_headers", Buffer.concat([files.get("_headers"), Buffer.from(`\n/${PACKED}*\n  Content-Encoding: br\n`)]));
}

export function extract(zip, digest, dir, pack = false) {
  const { files, manifest } = validate(zip, digest);
  if (existsSync(dir) && readdirSync(dir).length) throw new Error(`${dir} is not empty`);
  if (pack) packModule(files);
  for (const [path, bytes] of files) {
    const target = join(dir, "build", path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, bytes);
  }
  writeFileSync(join(dir, "manifest.sha256"), manifest);
  return files.size;
}

export function checkModule(origin, dir) {
  const manifest = readManifest(readFileSync(join(dir, "manifest.sha256"), "utf8"));
  const path = [...manifest.keys()].find((path) => MODULE.test(path));
  if (!path) throw new Error(`manifest.sha256 lists no module ${PACKED}<hash>.wasm`);
  const url = `${origin}/${path}`;
  const body = join(dir, "served-module");
  for (const accept of ["br", "gzip", "identity"]) {
    const encoding = execFileSync(
      "curl",
      ["-fsS", "--retry", "6", "--retry-all-errors", "-H", `Accept-Encoding: ${accept}`, "-o", body, "-w", "%header{content-encoding}", url],
      { encoding: "utf8" },
    );
    if (encoding && encoding !== accept) throw new Error(`${url}: a client that accepts ${accept} got Content-Encoding ${encoding}`);
    if (sha256(DECODE[encoding](readFileSync(body))) !== manifest.get(path)) throw new Error(`${url}: a client that accepts ${accept} got another module than the build`);
  }
  return url;
}

function pattern(rule) {
  if (!rule.startsWith("/")) throw new Error(`_headers: unsupported rule ${rule}`);
  const source = rule
    .split(/(\*|:[A-Za-z]\w*)/)
    .map((part, i) => (i % 2 === 0 ? part.replace(/[.+?^${}()|[\]\\]/g, "\\$&") : part === "*" ? ".*" : "[^/]+"))
    .join("");
  return new RegExp(`^${source}$`);
}

export function expectedHeaders(rules, path) {
  const expected = new Map();
  let applies = false;
  for (const line of rules.split("\n")) {
    if (!line.trim() || line.trimStart().startsWith("#")) continue;
    if (!/^\s/.test(line)) {
      applies = pattern(line.trim()).test(path);
      continue;
    }
    if (!applies) continue;
    const match = /^\s+([!A-Za-z0-9-]+?)\s*:\s*(.*)$/.exec(line);
    if (!match || match[1].startsWith("!")) throw new Error(`_headers: unsupported line ${JSON.stringify(line)}`);
    const name = match[1].toLowerCase();
    expected.set(name, expected.has(name) ? `${expected.get(name)}, ${match[2].trim()}` : match[2].trim());
  }
  return expected;
}

export function missingHeaders(rules, path, response) {
  const blocks = response.split(/\r?\n(?=HTTP\/)/);
  const served = new Map();
  for (const line of blocks.at(-1).split(/\r?\n/).slice(1)) {
    const cut = line.indexOf(":");
    if (cut > 0) served.set(line.slice(0, cut).trim().toLowerCase(), line.slice(cut + 1).trim());
  }
  return [...expectedHeaders(rules, path)]
    .filter(([name, value]) => served.get(name) !== value)
    .map(([name, value]) => `${path}: expected ${name}: ${value}, served ${served.get(name) ?? "nothing"}`);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  try {
    if (args[0] === "headers" && args.length === 3) {
      const missing = missingHeaders(readFileSync(args[1], "utf8"), args[2], readFileSync(0, "utf8"));
      for (const line of missing) console.error(line);
      process.exit(missing.length ? 1 : 0);
    }
    if (args[0] === "module" && args.length === 3) {
      console.log(`site-artifact: ${checkModule(args[1], args[2])} is the module as built, with Brotli, gzip and no compression`);
      process.exit(0);
    }
    const pack = args[3] === "--pack";
    if (args.length !== (pack ? 4 : 3)) {
      console.error("usage: node tools/site-artifact.mjs <zip> <sha256:digest> <dir> [--pack] | module <origin> <dir> | headers <_headers> <path> < response");
      process.exit(2);
    }
    const count = extract(readFileSync(args[0]), args[1], args[2], pack);
    console.log(`site-artifact: ${count} files match manifest.sha256, extracted to ${args[2]}`);
  } catch (error) {
    console.error(`site-artifact: ${error.message}`);
    process.exit(1);
  }
}
