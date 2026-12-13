import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, linkSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";

const SCRIPT = readFileSync("static/install", "utf8");
const LATEST = "9.9.0";
const PINNED = "9.8.0";
const PLATFORMS = ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"];

type Machine = { os: string; arch: string; glibc?: string; translated?: boolean };
type Run = { status: number | null; stdout: string; stderr: string };

let server: Server;
let releases: string;
let work: string;
let assets: Map<string, Buffer>;
const requests: string[] = [];
let location: string;
let hold: Promise<void> | undefined;

const asset = (version: string, file = `sosie-${version}-linux-x64.tar.gz`) => `/releases/download/v${version}/${file}`;
const sums = (version: string) => asset(version, "SHA256SUMS");

function archive(version: string, platform: string, body = `echo "sosie ${version}"`): Buffer {
  const name = `sosie-${version}-${platform}`;
  const stage = mkdtempSync(join(work, "stage-"));
  mkdirSync(join(stage, name));
  writeFileSync(join(stage, name, "sosie"), `#!/bin/sh\n[ "$1" = action3 ] && exit 3\n${body}\n`, { mode: 0o755 });
  const tar = spawnSync("tar", ["-czf", "-", "-C", stage, name], { maxBuffer: 1 << 24 });
  expect(tar.status, String(tar.stderr)).toBe(0);
  return tar.stdout;
}

function release(version: string) {
  const sums: string[] = [];
  for (const platform of PLATFORMS) {
    const name = `sosie-${version}-${platform}.tar.gz`;
    const bytes = archive(version, platform);
    assets.set(`/releases/download/v${version}/${name}`, bytes);
    sums.push(`${createHash("sha256").update(bytes).digest("hex")}  ${name}`);
  }
  assets.set(`/releases/download/v${version}/SHA256SUMS`, Buffer.from(`${sums.join("\n")}\n`));
}

test.beforeAll(async () => {
  work = mkdtempSync(join(tmpdir(), "sosie-install-"));
  assets = new Map();
  release(LATEST);
  release(PINNED);
  server = createServer(async (request, response) => {
    const url = request.url!;
    requests.push(url);
    if (url === "/releases/latest") {
      response.writeHead(302, { location }).end();
      return;
    }
    if (url === "/short") {
      response.writeHead(200, { "content-length": Buffer.byteLength(SCRIPT), connection: "close" }).end(SCRIPT.split("main() {")[0]);
      return;
    }
    const body = assets.get(url);
    if (url.endsWith(".tar.gz")) await hold;
    response.writeHead(body ? 200 : 404).end(body);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  releases = `http://127.0.0.1:${(server.address() as AddressInfo).port}/releases`;
});

test.afterAll(async () => {
  await new Promise((resolve) => server.close(resolve));
  rmSync(work, { recursive: true, force: true });
});

test.beforeEach(() => {
  location = `${releases}/tag/v${LATEST}`;
  requests.length = 0;
});

function fakeBin({ os, arch, glibc, translated }: Machine): string {
  const bin = mkdtempSync(join(work, "bin-"));
  writeFileSync(join(bin, "uname"), `#!/bin/sh\ncase "$1" in -s) echo ${os} ;; -m) echo ${arch} ;; *) exit 1 ;; esac\n`, { mode: 0o755 });
  writeFileSync(join(bin, "getconf"), glibc ? `#!/bin/sh\necho "glibc ${glibc}"\n` : "#!/bin/sh\nexit 1\n", { mode: 0o755 });
  writeFileSync(join(bin, "sysctl"), `#!/bin/sh\necho ${translated ? 1 : 0}\n`, { mode: 0o755 });
  return bin;
}

function install(machine: Machine, args: string[] = [], env: Record<string, string> = {}, script = SCRIPT): Promise<Run & { home: string }> {
  const home = env.HOME ?? mkdtempSync(join(work, "home-"));
  const { SOSIE_VERSION: _version, SOSIE_INSTALL_DIR: _dir, ...inherited } = process.env;
  const child = spawn("sh", ["-s", "--", ...args], {
    env: { ...inherited, HOME: home, SHELL: "/bin/zsh", SOSIE_RELEASES_URL: releases, ...env, PATH: `${fakeBin(machine)}:${env.PATH ?? "/usr/bin:/bin"}` },
  });
  child.stdin.end(script);
  let stdout = "";
  let stderr = "";
  child.stdout.on("data", (chunk) => (stdout += chunk));
  child.stderr.on("data", (chunk) => (stderr += chunk));
  return new Promise((resolve) => child.on("close", (status) => resolve({ status, stdout, stderr, home })));
}

const LINUX: Machine = { os: "Linux", arch: "x86_64", glibc: "2.39" };

test("without options the script installs the latest release into a new ~/.local/bin and prints the PATH line", async () => {
  const run = await install(LINUX);
  expect(run.status, run.stderr).toBe(0);
  const bin = join(run.home, ".local/bin");
  expect(run.stdout).toContain(`installed ${bin}/sosie`);
  expect(run.stdout).toContain(`sosie ${LATEST}`);
  expect(run.stdout).toContain(`echo 'export PATH="${bin}:$PATH"' >> "${run.home}/.zshrc"`);
  const exe = join(bin, "sosie");
  expect(spawnSync(exe, ["--version"], { encoding: "utf8" }).stdout).toBe(`sosie ${LATEST}\n`);
  expect(requests).toEqual(["/releases/latest", sums(LATEST), asset(LATEST)]);
  const before = statSync(exe);
  requests.length = 0;
  const warm = await install(LINUX, [], { HOME: run.home });
  expect(warm.status, warm.stderr).toBe(0);
  expect(warm.stdout).toContain(exe);
  expect(requests).toEqual(["/releases/latest", sums(LATEST)]);
  expect(statSync(exe)).toMatchObject({ ino: before.ino, mtimeMs: before.mtimeMs });
});

test("--version and SOSIE_VERSION install the named release without asking for the latest", async () => {
  for (const [args, env] of [
    [["--version", PINNED], {}],
    [[`--version=v${PINNED}`], { SOSIE_VERSION: LATEST }],
    [[], { SOSIE_VERSION: `v${PINNED}` }],
  ] as const) {
    requests.length = 0;
    const dir = join(mkdtempSync(join(work, "pinned-")), "deep", "bin");
    const run = await install(LINUX, [...args], { ...env, SOSIE_INSTALL_DIR: dir });
    expect(run.status, run.stderr).toBe(0);
    expect(spawnSync(join(dir, "sosie"), ["--version"], { encoding: "utf8" }).stdout).toBe(`sosie ${PINNED}\n`);
    expect(requests).not.toContain("/releases/latest");
  }
});

test("each machine gets the archive of its system and CPU", async () => {
  for (const [machine, platform] of [
    [{ os: "Darwin", arch: "arm64" }, "darwin-arm64"],
    [{ os: "Darwin", arch: "x86_64" }, "darwin-x64"],
    [{ os: "Darwin", arch: "x86_64", translated: true }, "darwin-arm64"],
    [{ os: "Linux", arch: "aarch64", glibc: "2.35" }, "linux-arm64"],
  ] as const) {
    requests.length = 0;
    const run = await install(machine);
    expect(run.status, run.stderr).toBe(0);
    expect(requests).toContain(asset(LATEST, `sosie-${LATEST}-${platform}.tar.gz`));
  }
});

function cachedArchive(dir: string) {
  const matches = readdirSync(dir).map((name) => join(dir, name)).filter((file) => readFileSync(file).equals(assets.get(asset(LATEST))!));
  expect(matches).toHaveLength(1);
  return matches[0]!;
}

test("a verified archive repairs changed bytes without running them and a damaged archive is downloaded again", async () => {
  const dir = mkdtempSync(join(work, "repair bin "));
  const run = () => install(LINUX, [], { SOSIE_INSTALL_DIR: dir });
  expect((await run()).status).toBe(0);
  const exe = join(dir, "sosie");
  const original = readFileSync(exe);
  const marker = join(dir, "ran");
  writeFileSync(exe, `#!/bin/sh\ntouch "${marker}"\necho sosie ${LATEST}\n`);
  requests.length = 0;
  expect((await run()).status).toBe(0);
  expect(existsSync(marker)).toBe(false);
  expect(readFileSync(exe)).toEqual(original);
  rmSync(exe);
  expect((await run()).status).toBe(0);
  expect(readFileSync(exe)).toEqual(original);
  expect(requests).not.toContain(asset(LATEST));
  writeFileSync(cachedArchive(dir), "corrupt");
  expect((await run()).status).toBe(0);
  expect(requests.filter((url) => url.endsWith(".tar.gz"))).toEqual([asset(LATEST)]);
  expect(readFileSync(exe)).toEqual(original);
});

test("failed updates leave a working installation intact", async () => {
  const dir = mkdtempSync(join(work, "update-"));
  const run = () => install(LINUX, [], { SOSIE_INSTALL_DIR: dir });
  location = `/releases/tag/v${PINNED}`;
  expect((await run()).status).toBe(0);
  const exe = join(dir, "sosie");
  const before = readFileSync(exe);
  const original = new Map(assets);
  async function rejected() {
    const result = await run();
    expect(result.status, result.stdout).not.toBe(0);
    expect(readFileSync(exe)).toEqual(before);
  }
  try {
    for (location of [`/other/tag/v${LATEST}`, `/releases/tag/v${LATEST}-rc.1`, `/releases/tag/v${LATEST}?x`]) await rejected();
    location = `${releases}/tag/v${LATEST}`;
    const manifest = original.get(sums(LATEST))!;
    assets.delete(sums(LATEST));
    await rejected();
    assets.set(sums(LATEST), Buffer.concat([manifest, manifest]));
    await rejected();
    assets.set(sums(LATEST), manifest);
    assets.delete(asset(LATEST));
    await rejected();
    assets.set(asset(LATEST), Buffer.from("bad digest"));
    await rejected();
    for (const bytes of [Buffer.from("not a tarball"), archive(LATEST, "linux-x64", `echo sosie ${PINNED}`), archive(LATEST, "linux-x64", `echo sosie ${LATEST}; exit 1`)]) {
      assets.set(asset(LATEST), bytes);
      assets.set(sums(LATEST), Buffer.from(`${createHash("sha256").update(bytes).digest("hex")}  sosie-${LATEST}-linux-x64.tar.gz\n`));
      await rejected();
    }
  } finally {
    assets = original;
  }
  expect((await run()).status).toBe(0);
  expect(spawnSync(exe, ["--version"], { encoding: "utf8" }).stdout).toBe(`sosie ${LATEST}\n`);
});

for (const destination of ["executable", "archive"]) {
  test(`a hard-linked ${destination} is not a private installation`, async () => {
    const dir = mkdtempSync(join(work, "linked-"));
    const run = () => install(LINUX, [], { SOSIE_INSTALL_DIR: dir });
    expect((await run()).status).toBe(0);
    const file = destination === "executable" ? join(dir, "sosie") : cachedArchive(dir);
    const alias = join(dir, "alias");
    linkSync(file, alias);
    requests.length = 0;
    const result = await run();
    expect(result.status, result.stdout).not.toBe(0);
    expect(requests).toEqual([]);
    expect(statSync(alias).nlink).toBe(2);
  });
}

test("a directory or link at the executable path never receives a staged file", async () => {
  for (const link of [false, true]) {
    const dir = mkdtempSync(join(work, "directory-"));
    const exe = join(dir, "sosie");
    if (link) symlinkSync(mkdtempSync(join(work, "target-")), exe);
    else mkdirSync(exe);
    expect((await install(LINUX, [], { SOSIE_INSTALL_DIR: dir })).status).not.toBe(0);
    expect(readdirSync(exe)).toEqual([]);
  }
});

for (const first of [PINNED, LATEST]) {
  test(`overlapping installs starting at ${first} finish on latest without downloading the same archive twice`, async () => {
    const dir = mkdtempSync(join(work, "parallel-"));
    const bin = mkdtempSync(join(work, "wait-"));
    const waiting = join(bin, "waiting");
    writeFileSync(join(bin, "sleep"), `#!/bin/sh\ntouch "${waiting}"\nexec /bin/sleep "$@"\n`, { mode: 0o755 });
    const run = () => install(LINUX, [], { SOSIE_INSTALL_DIR: dir, PATH: `${bin}:/usr/bin:/bin` });
    location = `${releases}/tag/v${first}`;
    const barrier = Promise.withResolvers<void>();
    hold = barrier.promise;
    const a = run();
    let b: ReturnType<typeof run>;
    try {
      await expect.poll(() => requests.includes(asset(first))).toBe(true);
      location = `${releases}/tag/v${LATEST}`;
      b = run();
      await expect.poll(() => existsSync(waiting) || requests.length > 3).toBe(true);
      expect(requests).toEqual(["/releases/latest", sums(first), asset(first)]);
    } finally {
      barrier.resolve();
      hold = undefined;
    }
    for (const result of await Promise.all([a, b])) expect(result.status, result.stderr).toBe(0);
    expect(spawnSync(join(dir, "sosie"), ["--version"], { encoding: "utf8" }).stdout).toBe(`sosie ${LATEST}\n`);
    expect((await run()).status).toBe(0);
    expect(requests.filter((url) => url.endsWith(".tar.gz"))).toEqual([...new Set([asset(first), asset(LATEST)])]);
    expect(requests.filter((url) => url === "/releases/latest")).toHaveLength(3);
  });
}

test("an archive whose SHA-256 differs from SHA256SUMS installs nothing", async () => {
  const path = `/releases/download/v${LATEST}/sosie-${LATEST}-linux-x64.tar.gz`;
  const genuine = assets.get(path)!;
  assets.set(path, Buffer.concat([genuine, Buffer.from([0])]));
  try {
    const run = await install(LINUX);
    expect(run.status).not.toBe(0);
    expect(run.stderr).toContain(`sosie-${LATEST}-linux-x64.tar.gz has SHA-256`);
    expect(existsSync(join(run.home, ".local/bin/sosie"))).toBe(false);
  } finally {
    assets.set(path, genuine);
  }
});

test("an unsupported system, CPU or libc is refused before any download", async () => {
  for (const [machine, message] of [
    [{ os: "FreeBSD", arch: "amd64" }, "sosie has no build for FreeBSD"],
    [{ os: "Linux", arch: "i686", glibc: "2.39" }, "sosie has no build for the i686 CPU"],
    [{ os: "Linux", arch: "x86_64", glibc: "2.31" }, "needs glibc 2.35 or newer, and this system has glibc 2.31"],
    [{ os: "Linux", arch: "x86_64" }, "this system has no glibc"],
  ] as const) {
    const run = await install(machine);
    expect(run.status).not.toBe(0);
    expect(run.stderr).toContain(message);
    expect(existsSync(join(run.home, ".local"))).toBe(false);
  }
  expect(requests).toEqual([]);
});

test("the documented before-use command stops on a failed transfer and runs only the verified path", async () => {
  const command = readFileSync("../docs/install.md", "utf8").match(/```sh\n([\s\S]*?)```/)![1]!;
  const home = mkdtempSync(join(work, "automation "));
  const normal = join(home, ".local/bin");
  const latest = join(home, ".local/share/sosie/latest");
  for (const dir of [normal, latest]) {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "sosie"), "#!/bin/sh\necho old\n", { mode: 0o755 });
  }
  writeFileSync(join(home, ".curlrc"), "ignore-content-length\n");
  const env = { HOME: home, CURL_HOME: home, PATH: `${normal}:/usr/bin:/bin`, SOSIE_INSTALL_DIR: normal, SOSIE_VERSION: PINNED, SOSIE_RELEASES_URL: `${releases}/wrong` };
  const run = (route: string, action = "--version") => install(LINUX, [], env, command.replace("https://sosie.page/install", new URL(route, releases).href).replace("--version", action));
  assets.set("/empty", Buffer.alloc(0));
  assets.set("/install", Buffer.from(SCRIPT.replace("https://github.com/stickerdaniel/sosie/releases", releases)));
  for (const [route, status] of [["/missing", 22], ["/short", 18], ["/empty", 1]] as const) {
    expect(await run(route)).toMatchObject({ status, stdout: "" });
  }
  expect(await run("/install")).toMatchObject({ status: 0, stdout: `sosie ${LATEST}\n` });
  expect(await run("/install", "action3")).toMatchObject({ status: 3, stdout: "" });
  expect(spawnSync(join(normal, "sosie"), { encoding: "utf8" }).stdout).toBe("old\n");
  location = "/invalid";
  expect(await run("/install")).toMatchObject({ status: 1, stdout: "" });
});

test("a version with a path or shell character is refused", async () => {
  for (const version of ["../1.0.0", "1.0.0/x", "1.0;id"]) {
    const run = await install(LINUX, ["--version", version]);
    expect(run.status).not.toBe(0);
    expect(run.stderr).toContain("is no sosie version");
  }
  expect(requests).toEqual([]);
});
