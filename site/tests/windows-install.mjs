import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { once } from "node:events";
import { closeSync, copyFileSync, existsSync, linkSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";

const old = "9.9.0";
const current = "9.10.0";
const pinned = "9.8.0-rc.1+build";
const latest = "/releases/latest";
const archive = (version) => `sosie-${version}-win32-x64.zip`;
const download = (version) => `/releases/download/v${version}/${archive(version)}`;
const sums = (version) => `/releases/download/v${version}/SHA256SUMS`;
const waiting = "waiting up to 30 seconds";
const inUse = /another\s+program\s+still\s+has/;
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
const script = readFileSync(new URL("../static/install.ps1", import.meta.url), "utf8");

function run(shell, file, env, seen = {}) {
  const child = spawn(shell, ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", file], {
    env, timeout: 120_000,
  });
  let stdout = "";
  let stderr = "";
  child.stdout.setEncoding("utf8").on("data", (data) => {
    stdout += data;
    for (const [text, notify] of Object.entries(seen)) {
      if (!stdout.includes(text)) continue;
      delete seen[text];
      notify(child);
    }
  });
  child.stderr.setEncoding("utf8").on("data", (data) => (stderr += data));
  return new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("close", (status, signal) => {
      if (status === null) reject(new Error(`${shell} stopped by ${signal}: ${stderr}`));
      else resolve({ status, stdout, stderr });
    });
  });
}

function success(result) {
  assert.equal(result.status, 0, result.stdout + result.stderr);
  return result.stdout;
}

function failure(result) {
  assert.notEqual(result.status, 0, result.stdout + result.stderr);
}

async function buildFixtures(root) {
  const versions = { old, current, pinned, wrong: "9.11.0", nonzero: "9.12.0", extra: "9.13.0" };
  const build = join(root, "build.ps1");
  writeFileSync(build, `
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
${Object.entries(versions).map(([id, version]) => `
$exe = Join-Path $PSScriptRoot '${id}.exe'
Add-Type -OutputAssembly $exe -OutputType ConsoleApplication -TypeDefinition @'
using System;
using System.IO;
using System.IO.Pipes;
using System.Reflection;
public class Program_${id} {
  static void Keep(string path, string mode, Action ready) {
    var share = mode == "none" ? FileShare.None : mode == "change" ? FileShare.ReadWrite : FileShare.Read;
    using (File.Open(path, FileMode.Open, FileAccess.Read, share)) {
      ready();
      Console.ReadLine();
      while (mode == "change") {
        try {
          using (var file = File.Open(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite)) file.WriteByte(1);
          mode = "changed";
        } catch (IOException) {
          System.Threading.Thread.Sleep(10);
        }
      }
    }
  }
  static int Hold(string mode, string pipeName, string path) {
    if (path != null) {
      Keep(path, mode, () => Console.WriteLine("ready"));
      return 0;
    }
    using (var pipe = new NamedPipeServerStream(pipeName)) {
      Console.WriteLine("ready");
      pipe.WaitForConnection();
      Keep(new StreamReader(pipe).ReadLine(), mode, () => pipe.WriteByte(1));
    }
    return 0;
  }
  public static int Main(string[] args) {
    if (args.Length > 2 && args[0] == "hold") return Hold(args[1], args[2], args.Length > 3 ? args[3] : null);
    if (args.Length != 1 || args[0] != "--version") return 2;
    string path = Assembly.GetExecutingAssembly().Location;
    File.AppendAllText(Environment.GetEnvironmentVariable("TRACE_FILE"), path + Environment.NewLine);
    string holder = Environment.GetEnvironmentVariable("HOLDER");
    if (holder != null) {
      using (var pipe = new NamedPipeClientStream(holder)) {
        pipe.Connect(30000);
        byte[] line = System.Text.Encoding.UTF8.GetBytes(path + "\\n");
        pipe.Write(line, 0, line.Length);
        pipe.ReadByte();
      }
    }
    Console.WriteLine("sosie ${id === "wrong" ? old : version}");
    ${id === "extra" ? 'Console.WriteLine("extra");' : ""}
    return ${id === "nonzero" ? 1 : 0};
  }
}
'@
$zip = [IO.Compression.ZipFile]::Open((Join-Path $PSScriptRoot '${id}.zip'), 'Create')
try {
  [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $exe, 'sosie-${version}-win32-x64/sosie.exe') | Out-Null
} finally {
  $zip.Dispose()
}
`).join("")}`);
  success(await run("powershell.exe", build, process.env));
  const assets = new Map();
  for (const [id, version] of Object.entries(versions)) {
    const bytes = readFileSync(join(root, `${id}.zip`));
    assets.set(download(version), bytes);
    assets.set(sums(version), `${digest(bytes)}  ${archive(version)}\n`);
  }
  return assets;
}

const driver = String.raw`
$ErrorActionPreference = 'Stop'
$processPath = $env:Path
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($env:TEST_ARCH) {
  $env:PROCESSOR_ARCHITEW6432 = $env:TEST_ARCH
  $env:PROCESSOR_ARCHITECTURE = 'x86'
}
if ($env:HOLD_EXE) { $hold = [IO.File]::OpenRead($env:HOLD_EXE) }
if ($env:TEST_PORT) {
  $local = New-Object Net.Sockets.TcpListener ([Net.IPAddress]::Loopback, $env:TEST_PORT)
  function Invoke-WebRequest {
    $local.Start()
    Microsoft.PowerShell.Utility\Invoke-WebRequest @args
  }
}
try {
  Write-Host 'starting installer'
  & "$PSScriptRoot\install.ps1" -NoPath
  if ($processPath -cne $env:Path -or $userPath -cne [Environment]::GetEnvironmentVariable('Path', 'User')) {
    throw 'PATH changed with -NoPath'
  }
} finally {
  if ($hold) { $hold.Dispose() }
  if ($local) { $local.Stop() }
}
`;

test("Windows latest installer", { skip: process.platform !== "win32" }, async (t) => {
  const root = mkdtempSync(join(tmpdir(), "sosie installer "));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const assets = await buildFixtures(root);
  const requests = [];
  let location;
  let hold;
  const server = createServer((request, response) => {
    const path = request.url;
    requests.push(path);
    if (path === latest) {
      if (location) response.writeHead(302, { location }).end();
      else response.writeHead(200).end();
      return;
    }
    if (path === "/short") {
      response.writeHead(200, { "Content-Type": "text/plain", "Content-Length": 500, Connection: "close" }).end("Write-Host 'partial'\n");
      return;
    }
    const body = assets.get(path);
    if (body === undefined) return response.writeHead(404).end();
    const send = () => response.writeHead(200, { "Content-Type": Buffer.isBuffer(body) ? "application/octet-stream" : "text/plain" }).end(body);
    if (hold && path === download(old)) hold(send);
    else send();
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => server.close());
  const origin = `http://127.0.0.1:${server.address().port}`;
  const releases = `${origin}/releases`;
  const official = "https://github.com/stickerdaniel/sosie/releases";
  assert.ok(script.includes(official));
  assets.set("/install.ps1", script.replace(official, releases));
  assets.set("/empty", "");
  writeFileSync(join(root, "install.ps1"), script);
  writeFileSync(join(root, "driver.ps1"), driver);
  const oldExe = readFileSync(join(root, "old.exe"));
  const newExe = readFileSync(join(root, "current.exe"));
  const inherited = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^(SOSIE_.*|LOCALAPPDATA|PATH|HOLD_EXE|HOLDER|TEST_ARCH|TEST_PORT)$/i.test(key)));
  function cachedArchive(bin) {
    const paths = readdirSync(bin).map((file) => join(bin, file));
    const matches = paths.filter((file) => readFileSync(file).equals(assets.get(download(old))));
    assert.equal(matches.length, 1);
    return matches[0];
  }

  for (const shell of ["powershell.exe", "pwsh"]) {
    function setup() {
      requests.length = 0;
      location = `${releases}/tag/v${old}`;
      const home = mkdtempSync(join(root, "local "));
      const bin = join(home, "sosie", "bin");
      const exe = join(bin, "sosie.exe");
      const trace = join(home, "trace.txt");
      const env = { ...inherited, LOCALAPPDATA: home, PATH: process.env.PATH, TRACE_FILE: trace, SOSIE_RELEASES_URL: releases };
      const install = (overrides = {}, seen) => run(shell, join(root, "driver.ps1"), { ...env, ...overrides }, seen);
      return { home, bin, exe, env, install, trace };
    }

    await t.test(`${shell} verifies fresh metadata, reuses the file and repairs either damaged copy`, async () => {
      const { bin, exe, install, trace } = setup();
      mkdirSync(bin, { recursive: true });
      writeFileSync(exe, newExe);
      assert.ok(success(await install()).includes(exe));
      assert.deepEqual(requests.splice(0), [latest, sums(old), download(old)]);
      assert.deepEqual(readFileSync(exe), oldExe);
      assert.ok(!readFileSync(trace, "utf8").includes(exe));
      utimesSync(exe, 1_000_000_000, 1_000_000_000);
      const before = statSync(exe);
      location = `/releases/tag/v${old}`;
      assert.ok(success(await install({ TEST_ARCH: "ARM64" })).includes(exe));
      assert.deepEqual(requests.splice(0), [latest, sums(old)]);
      assert.equal(statSync(exe).mtimeMs, before.mtimeMs);
      assert.equal(statSync(exe).ino, before.ino);
      for (const damage of [() => rmSync(exe), () => writeFileSync(exe, Buffer.concat([oldExe, Buffer.from("changed")]))]) {
        damage();
        rmSync(trace);
        success(await install());
        assert.deepEqual(requests.splice(0), [latest, sums(old)]);
        assert.deepEqual(readFileSync(exe), oldExe);
        assert.ok(!readFileSync(trace, "utf8").includes(exe));
      }
      const cache = cachedArchive(bin);
      writeFileSync(cache, "damaged");
      success(await install());
      assert.deepEqual(requests.splice(0), [latest, sums(old), download(old)]);
      location = `${releases}/tag/v${current}`;
      success(await install());
      assert.deepEqual(requests, [latest, sums(current), download(current)]);
      assert.deepEqual(readFileSync(exe), newExe);
      assert.deepEqual(readFileSync(cache), assets.get(download(current)));
    });

    await t.test(`${shell} preserves explicit releases and rejects unsupported CPUs before creating the target`, async () => {
      const { home, bin, install } = setup();
      failure(await install({ TEST_ARCH: "x86" }));
      assert.ok(!existsSync(bin));
      failure(await install({ SOSIE_VERSION: "../bad" }));
      assert.deepEqual(requests, []);
      const dir = join(home, "custom");
      success(await install({ SOSIE_VERSION: `v${pinned}`, SOSIE_INSTALL_DIR: dir }));
      assert.deepEqual(requests, [sums(pinned), download(pinned)]);
      assert.deepEqual(readFileSync(join(dir, "sosie.exe")), readFileSync(join(root, "pinned.exe")));
    });

    await t.test(`${shell} leaves a working installation intact on release and publication errors`, async () => {
      const { bin, exe, install } = setup();
      success(await install());
      const clean = readdirSync(bin);
      const leftover = join(bin, ".sosie-update-4712");
      mkdirSync(leftover);
      writeFileSync(join(leftover, "original"), "only copy");
      const files = readdirSync(bin);
      async function rejected(expected, overrides) {
        requests.length = 0;
        const result = await install(overrides);
        failure(result);
        assert.deepEqual(requests, expected);
        assert.deepEqual(readFileSync(exe), oldExe);
        assert.deepEqual(readdirSync(bin), files);
        assert.equal(readFileSync(join(leftover, "original"), "utf8"), "only copy");
        return result;
      }
      for (location of [undefined, "/other/tag/v9.10.0", "/releases/tag/v9.10.0-rc.1", `${origin}/tag/v9.10.0`]) {
        await rejected([latest]);
      }
      location = `${releases}/tag/v${current}`;
      const valid = assets.get(sums(current));
      const bytes = assets.get(download(current));
      try {
        for (const metadata of [undefined, valid.repeat(2), valid.toUpperCase(), `bad  ${archive(current)}\n`]) {
          assets.set(sums(current), metadata);
          await rejected([latest, sums(current)]);
        }
        const all = [latest, sums(current), download(current)];
        assets.set(sums(current), valid);
        assets.delete(download(current));
        await rejected(all);
        assets.set(download(current), Buffer.concat([bytes, Buffer.from("changed")]));
        await rejected(all);
        const broken = Buffer.from("invalid zip");
        assets.set(download(current), broken);
        assets.set(sums(current), `${digest(broken)}  ${archive(current)}\n`);
        await rejected(all);
      } finally {
        assets.set(sums(current), valid);
        assets.set(download(current), bytes);
      }
      for (const version of ["9.11.0", "9.12.0", "9.13.0"]) {
        location = `${releases}/tag/v${version}`;
        await rejected([latest, sums(version), download(version)]);
      }
      location = `${releases}/tag/v${current}`;
      const { stderr } = await rejected([latest, sums(current), download(current)], { HOLD_EXE: exe });
      assert.match(stderr, inUse);
      assert.deepEqual(readFileSync(join(bin, ".sosie.zip")), assets.get(download(old)));
      requests.length = 0;
      success(await install());
      assert.deepEqual(requests, [latest, sums(current), download(current)]);
      assert.deepEqual(readFileSync(exe), newExe);
      assert.deepEqual(readdirSync(bin), clean);
    });

    async function holding(mode, use, ...path) {
      const name = `sosie-${randomUUID()}`;
      const child = spawn(join(root, "old.exe"), ["hold", mode, name, ...path], { stdio: ["pipe", "pipe", "inherit"] });
      const closed = once(child, "close");
      await once(child.stdout, "data");
      try {
        return await use({ HOLDER: name }, () => child.stdin.end("\n"));
      } finally {
        child.kill();
        await closed;
      }
    }

    await t.test(`${shell} waits while another program has the new program open`, async () => {
      const { bin, exe, install } = setup();
      for (const [version, bytes] of [[old, oldExe], [current, newExe]]) {
        location = `${releases}/tag/v${version}`;
        const stdout = success(await holding("read", (env, release) => install(env, { [waiting]: release })));
        assert.ok(stdout.includes(waiting), stdout);
        assert.deepEqual(readFileSync(exe), bytes);
        assert.deepEqual(readdirSync(bin).sort(), [".sosie.lock", ".sosie.zip", "sosie.exe"]);
      }
    });

    await t.test(`${shell} keeps the old pair after a kill during the wait and removes what the kill left`, async () => {
      const { bin, exe, install } = setup();
      success(await install());
      const clean = readdirSync(bin);
      location = `${releases}/tag/v${current}`;
      await assert.rejects(holding("read", () => install({}, { [waiting]: (child) => child.kill() }), exe), /stopped by/);
      assert.deepEqual(readFileSync(exe), oldExe);
      assert.deepEqual(readFileSync(join(bin, ".sosie.zip")), assets.get(download(old)));
      const left = readdirSync(bin).filter((name) => !clean.includes(name)).map((name) => name.replace(/[0-9a-f]{32}/, "<id>"));
      assert.deepEqual(left.sort(), [".sosie-<id>.exe", ".sosie-<id>.old.zip", ".sosie-<id>.txt", ".sosie-<id>.zip"]);
      success(await install());
      assert.deepEqual(readFileSync(exe), newExe);
      assert.deepEqual(readdirSync(bin), clean);
    });

    await t.test(`${shell} removes only the leftovers of a stopped run`, async () => {
      const { home, bin, exe, install } = setup();
      success(await install());
      const clean = readdirSync(bin);
      const id = "0123456789abcdef".repeat(2);
      const target = join(home, "target");
      const file = (...path) => {
        mkdirSync(join(...path, ".."), { recursive: true });
        writeFileSync(join(...path), "x");
      };
      file(target, "untouched");
      const kept = [`.sosie-${id}.zip.bak`, `.sosie-${id.slice(1)}.zip`, `.sosie-${id.slice(1)}G.exe`, `.sosie-${id}.dll`, "sosie.exe~RFxyz.TMP", "sosie.exe~RF12.TMP.txt", ".sosie-update-12a", ".sosie-update-7", "notes.txt"];
      for (const name of kept) file(bin, name);
      for (const name of [".sosie-update-012", ".sosie-update-", `.sosie-${id.replace("0", "1")}.zip`]) {
        file(bin, name, "untouched");
        kept.push(name);
      }
      symlinkSync(target, join(bin, ".sosie-update-99"), "junction");
      kept.push(".sosie-update-99");
      for (const name of [`.sosie-${id}.zip`, `.sosie-${id}.old.zip`, `.sosie-${id}.exe`, `.sosie-${id}.txt`, "sosie.exe~RF2ef48.TMP"]) file(bin, name);
      file(bin, ".sosie-update-4712", "latest", "sosie.exe");
      file(bin, `.sosie-update-${process.pid}`, "original");
      const open = `.sosie-${id.replace("0", "2")}.txt`;
      file(bin, open);
      file(bin, ".sosie-update-4716", "latest", "open");
      const running = `.sosie-${id.replace("0", "3")}.exe`;
      copyFileSync(exe, join(bin, running));
      const program = spawn(join(bin, running), ["hold", "read", "unused", join(target, "untouched")], { stdio: ["pipe", "pipe", "inherit"] });
      const closed = once(program, "close");
      await once(program.stdout, "data");
      const handles = [join(bin, open), join(bin, ".sosie-update-4716", "latest", "open")].map((path) => openSync(path));
      try {
        const stdout = success(await install());
        assert.ok(!stdout.includes(".sosie-"), stdout);
        assert.deepEqual(readdirSync(bin).sort(), [...clean, ...kept, open, ".sosie-update-4716", running].sort());
      } finally {
        handles.forEach((handle) => closeSync(handle));
        program.stdin.end("\n");
        await closed;
      }
      const plant = ({ pid }) => [1, pid, 99999].forEach((number) => file(bin, `.sosie-update-${number}`, "original"));
      success(await install({}, { "starting installer": plant }));
      assert.deepEqual(readdirSync(bin).sort(), [...clean, ...kept].sort());
      assert.deepEqual(readdirSync(target), ["untouched"]);
    });

    await t.test(`${shell} removes the program it replaced while it ran`, async () => {
      const { bin, exe, install, home } = setup();
      success(await install());
      const clean = readdirSync(bin);
      writeFileSync(join(home, "file"), "x");
      const program = spawn(exe, ["hold", "read", "unused", join(home, "file")], { stdio: ["pipe", "pipe", "inherit"] });
      const closed = once(program, "close");
      await once(program.stdout, "data");
      location = `${releases}/tag/v${current}`;
      success(await install());
      const [left] = readdirSync(bin).filter((name) => !clean.includes(name));
      assert.match(left, /^sosie\.exe~RF[0-9a-f]+\.TMP$/);
      program.stdin.end("\n");
      await closed;
      success(await install());
      assert.deepEqual(readdirSync(bin), clean);
    });

    await t.test(`${shell} waits while another program has the cached archive open`, async () => {
      const { bin, install } = setup();
      success(await install());
      const cache = cachedArchive(bin);
      requests.length = 0;
      const stdout = success(await holding("none", (_, release) => install({}, { [waiting]: release }), cache));
      assert.ok(stdout.includes(waiting), stdout);
      assert.deepEqual(requests, [latest, sums(old)]);
    });

    await t.test(`${shell} waits while the local port of a download is in use`, async () => {
      const { exe, install } = setup();
      const other = createServer().listen(0, "127.0.0.1");
      await once(other, "listening");
      const result = await install({ TEST_PORT: other.address().port }, { [waiting]: () => other.close() });
      other.close();
      const stdout = success(result);
      assert.ok(stdout.includes(waiting), stdout);
      assert.deepEqual(requests, [latest, sums(old), download(old)]);
      assert.deepEqual(readFileSync(exe), oldExe);
    });

    await t.test(`${shell} keeps the old program and its archive if the new program stays open`, async () => {
      const { bin, exe, install } = setup();
      success(await install());
      location = `${releases}/tag/v${current}`;
      const result = await holding("read", (env) => install(env));
      failure(result);
      assert.match(result.stderr, inUse);
      assert.deepEqual(readFileSync(exe), oldExe);
      cachedArchive(bin);
      success(await install());
      assert.deepEqual(readFileSync(exe), newExe);
    });

    await t.test(`${shell} refuses a new program that changes during the wait`, async () => {
      const { exe, install } = setup();
      success(await install());
      location = `${releases}/tag/v${current}`;
      const result = await holding("change", (env, release) => install(env, { [waiting]: release }));
      failure(result);
      assert.match(result.stderr.replace(/[\s|]+/g, " "), /changed after its check/);
      assert.deepEqual(readFileSync(exe), oldExe);
    });

    await t.test(`${shell} refuses directories and links at the program and cache destinations`, async () => {
      const { home, bin, exe, install } = setup();
      success(await install());
      const cache = cachedArchive(bin);
      const target = join(home, "untouched");
      mkdirSync(target);
      for (const file of [cache, exe]) {
        const saved = readFileSync(file);
        const link = join(home, "alias");
        linkSync(file, link);
        failure(await install());
        rmSync(link);
        rmSync(file);
        mkdirSync(file);
        failure(await install());
        assert.deepEqual(readdirSync(file), []);
        rmSync(file, { recursive: true });
        symlinkSync(target, file, "junction");
        failure(await install());
        assert.deepEqual(readdirSync(target), []);
        rmSync(file, { recursive: true });
        writeFileSync(file, saved);
      }
    });

    for (const next of [old, current]) {
      await t.test(`${shell} serializes ${old} then ${next} before checking latest`, async () => {
        const { install, exe, bin } = setup();
        const blocked = Promise.withResolvers();
        const ready = Promise.withResolvers();
        hold = blocked.resolve;
        const first = install();
        const send = await Promise.race([blocked.promise, first.then((result) => assert.fail(result.stderr))]);
        hold = undefined;
        writeFileSync(join(bin, `.sosie-${"a".repeat(32)}.txt`), "x");
        const active = readdirSync(bin);
        location = `${releases}/tag/v${next}`;
        const second = install({}, { "starting installer": ready.resolve });
        try {
          await Promise.race([ready.promise, second.then((result) => assert.fail(result.stderr))]);
          await Promise.race([second, delay(500)]);
          assert.deepEqual(requests, [latest, sums(old), download(old)]);
          assert.deepEqual(readdirSync(bin), active);
        } finally {
          send();
        }
        success(await first);
        success(await second);
        assert.deepEqual(readdirSync(bin).sort(), [".sosie.lock", ".sosie.zip", "sosie.exe"]);
        assert.deepEqual(requests.splice(0), [latest, sums(old), download(old), latest, sums(next), ...(next === old ? [] : [download(next)])]);
        assert.deepEqual(readFileSync(exe), next === old ? oldExe : newExe);
        success(await install());
        assert.deepEqual(requests, [latest, sums(next)]);
      });
    }

    const hosted = process.env.GITHUB_ACTIONS === "true" && process.env.RUNNER_ENVIRONMENT === "github-hosted";
    await t.test(`${shell} sets both PATHs on an ordinary warm install`, { skip: !hosted }, async () => {
      const { home, bin, env, install } = setup();
      success(await install());
      requests.length = 0;
      const file = join(home, "ordinary.ps1");
      writeFileSync(file, String.raw`
$ErrorActionPreference = 'Stop'
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
try {
  $before = $key.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  if ($null -ne $before) { $kind = $key.GetValueKind('Path') }
  Invoke-RestMethod '${origin}/install.ps1' | Invoke-Expression
  if (($env:Path -split ';') -notcontains '${bin}') { throw 'missing process PATH entry' }
  if (($key.GetValue('Path') -split ';') -notcontains '${bin}') { throw 'missing user PATH entry' }
} finally {
  if ($null -eq $before) { $key.DeleteValue('Path', $false) }
  else { $key.SetValue('Path', $before, $kind) }
  $key.Close()
}
`);
      success(await run(shell, file, env));
      assert.deepEqual(requests, ["/install.ps1", latest, sums(old)]);
    });
  }
});
