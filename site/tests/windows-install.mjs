import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";

const old = "9.9.0";
const current = "9.10.0";
const pinned = "9.8.0-rc.1+build";
const latest = "/releases/latest";
const archive = (version) => `sosie-${version}-win32-x64.zip`;
const download = (version) => `/releases/download/v${version}/${archive(version)}`;
const sums = (version) => `/releases/download/v${version}/SHA256SUMS`;
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
const script = readFileSync(new URL("../static/install.ps1", import.meta.url), "utf8");

function run(shell, file, env, ready) {
  const child = spawn(shell, ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", file], {
    env, timeout: 120_000,
  });
  let stdout = "";
  let stderr = "";
  child.stdout.setEncoding("utf8").on("data", (data) => {
    stdout += data;
    if (stdout.includes("starting installer")) ready?.();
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
using System.Reflection;
public class Program_${id} {
  public static int Main(string[] args) {
    if (args.Length != 1 || args[0] != "--version") return 2;
    string path = Assembly.GetExecutingAssembly().Location;
    File.AppendAllText(Environment.GetEnvironmentVariable("TRACE_FILE"), path + Environment.NewLine);
    Console.WriteLine("sosie ${id === "wrong" ? old : version}");
    ${id === "extra" ? 'Console.WriteLine("extra");' : ""}
    if (Path.GetFileName(path) == "sosie.exe" && Environment.GetEnvironmentVariable("EXIT_THREE") == "1") return 3;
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
try {
  Write-Host 'starting installer'
  & "$PSScriptRoot\install.ps1" -NoPath
  if ($processPath -cne $env:Path -or $userPath -cne [Environment]::GetEnvironmentVariable('Path', 'User')) {
    throw 'PATH changed with -NoPath'
  }
} finally {
  if ($hold) { $hold.Dispose() }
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
  const inherited = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^(SOSIE_.*|LOCALAPPDATA|PATH|HOLD_EXE|TEST_ARCH|EXIT_THREE)$/i.test(key)));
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
      const install = (overrides = {}, ready) => run(shell, join(root, "driver.ps1"), { ...env, ...overrides }, ready);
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
      const files = readdirSync(bin);
      async function rejected(expected, overrides) {
        requests.length = 0;
        failure(await install(overrides));
        assert.deepEqual(requests, expected);
        assert.deepEqual(readFileSync(exe), oldExe);
        assert.deepEqual(readdirSync(bin), files);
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
      await rejected([latest, sums(current), download(current)], { HOLD_EXE: exe });
      requests.length = 0;
      success(await install());
      assert.deepEqual(requests, [latest, sums(current)]);
      assert.deepEqual(readFileSync(exe), newExe);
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
        const { install, exe } = setup();
        const blocked = Promise.withResolvers();
        const ready = Promise.withResolvers();
        hold = blocked.resolve;
        const first = install();
        const send = await Promise.race([blocked.promise, first.then((result) => assert.fail(result.stderr))]);
        hold = undefined;
        location = `${releases}/tag/v${next}`;
        const second = install({}, ready.resolve);
        try {
          await Promise.race([ready.promise, second.then((result) => assert.fail(result.stderr))]);
          await Promise.race([second, delay(500)]);
          assert.deepEqual(requests, [latest, sums(old), download(old)]);
        } finally {
          send();
        }
        success(await first);
        success(await second);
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

    await t.test(`${shell} runs the documented command only after a complete installer and propagates native exit 3`, async () => {
      const { home, bin, exe, env, trace } = setup();
      const guide = readFileSync(new URL("../../docs/install.md", import.meta.url), "utf8");
      const block = /^```powershell\r?\n([\s\S]*?)^```/m.exec(guide)?.[1];
      const endpoint = "https://sosie.page/install.ps1";
      assert.ok(block?.includes(endpoint));
      const file = join(home, "before-use.ps1");
      const earlier = join(home, "earlier");
      const reserved = join(home, "sosie", "latest", "sosie.exe");
      for (const dir of [earlier, bin, join(home, "sosie", "latest")]) mkdirSync(dir, { recursive: true });
      copyFileSync(join(root, "pinned.exe"), join(earlier, "sosie.exe"));
      writeFileSync(exe, oldExe);
      writeFileSync(reserved, oldExe);
      location = `${releases}/tag/v${current}`;
      function beforeUse(route, overrides) {
        requests.length = 0;
        writeFileSync(trace, "");
        writeFileSync(file, block.replace(endpoint, origin + route));
        return run(shell, file, {
          ...env, PATH: [earlier, bin, env.PATH].join(delimiter),
          SOSIE_INSTALL_DIR: bin, SOSIE_VERSION: old, SOSIE_RELEASES_URL: `${origin}/wrong`, ...overrides,
        });
      }
      for (const route of ["/missing", "/empty", "/short"]) {
        failure(await beforeUse(route));
        assert.deepEqual(requests, [route]);
        assert.equal(readFileSync(trace, "utf8"), "");
        assert.deepEqual(readFileSync(reserved), oldExe);
      }
      const result = await beforeUse("/install.ps1", { EXIT_THREE: "1" });
      assert.equal(result.status, 3, result.stdout + result.stderr);
      assert.deepEqual(requests, ["/install.ps1", latest, sums(current), download(current)]);
      assert.deepEqual(readFileSync(reserved), newExe);
      assert.ok(success(await beforeUse("/install.ps1")).includes(`sosie ${current}`));
      assert.deepEqual(requests, ["/install.ps1", latest, sums(current)]);
      assert.equal(readFileSync(trace, "utf8").trim().split(/\r?\n/).at(-1), reserved);
      location = undefined;
      failure(await beforeUse("/install.ps1"));
      assert.deepEqual(requests, ["/install.ps1", latest]);
      assert.equal(readFileSync(trace, "utf8"), "");
      assert.deepEqual(readFileSync(exe), oldExe);
      assert.deepEqual(readFileSync(join(earlier, "sosie.exe")), readFileSync(join(root, "pinned.exe")));
    });
  }
});
