import concurrent.futures
import contextlib
import hashlib
import io
import json
import os
import platform
import secrets
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

current, production, scratch = map(Path, sys.argv[1:])
old = "9.9.0"
latest = "9.10.0"


def build(version, fail=False):
    command = [os.environ["CARGO"], "rustc", "-p", "sosie-cli", "--offline", "--locked", "--test", "update", "--message-format=json"]
    if current.parent.parent.name == "release":
        command.append("--release")
    command.extend(["--", "-C", f"metadata=fixture{version}{fail}"])
    environment = {k: v for k, v in os.environ.items() if not k.startswith(("CARGO_PKG_", "CARGO_MANIFEST_"))}
    environment["SOSIE_TEST_VERSION"] = version
    if fail:
        environment["SOSIE_TEST_FAIL"] = "1"
    result = subprocess.run(command, cwd="../..", env=environment,
                            stdout=subprocess.PIPE, text=True, check=True)
    return next(Path(row["executable"]) for row in map(json.loads, result.stdout.splitlines())
                if row.get("executable") and row["target"]["name"] == "update")


previous = build(old)
nonzero = build(old, fail=True)
windows = os.name == "nt"
machine = "arm64" if platform.machine().lower() in ("aarch64", "arm64") else "x64"
target = "win32-x64" if windows else f"{sys.platform}-{machine}"
program = "sosie.exe" if windows else "sosie"
suffix = ".zip" if windows else ".tar.gz"
default = "sosie/bin" if windows else ".local/bin"
reserved = "sosie/latest" if windows else ".local/share/sosie/latest"
installer = Path("../../site/static/install.ps1").resolve()
lookup = "/releases/latest"
requests = []
assets = {}
release = latest
waiting = threading.Event()
resume = threading.Event()
resume.set()
account = None


def sums(version):
    return f"/releases/download/v{version}/SHA256SUMS"


def archive(version):
    return f"/releases/download/v{version}/sosie-{version}-{target}{suffix}"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def package(version, binary):
    data = io.BytesIO()
    member = f"sosie-{version}-{target}/{program}"
    if windows:
        with zipfile.ZipFile(data, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
            z.write(binary, member)
    else:
        with tarfile.open(fileobj=data, mode="w:gz", compresslevel=1) as tar:
            tar.add(binary, member)
    blob = data.getvalue()
    name = archive(version)
    assets[name] = blob
    assets[sums(version)] = f"{digest(blob)}  {Path(name).name}\n".encode()


class Releases(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        requests.append(self.path)
        if self.path == lookup:
            waiting.set()
            assert resume.wait(60)
            self.send_response(302)
            self.send_header("Location", f"{endpoint}/tag/v{release}")
            self.end_headers()
        elif self.path in assets:
            blob = assets[self.path]
            self.send_response(200)
            self.send_header("Content-Length", str(len(blob)))
            self.end_headers()
            self.wfile.write(blob)
        else:
            self.send_error(404)


def windows_owners(*paths, prepare=False):
    import ctypes
    from ctypes import byref, wintypes

    token_query, token_user, file_object, owner_information = 8, 1, 1, 1
    security = ctypes.WinDLL("advapi32", use_last_error=True)
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)

    def check(succeeded, error=None):
        if not succeeded:
            raise ctypes.WinError(ctypes.get_last_error() if error is None else error)

    token = wintypes.HANDLE()
    check(security.OpenProcessToken(wintypes.HANDLE(-1), token_query, byref(token)))
    identity = ctypes.create_string_buffer(256)
    check(security.GetTokenInformation(token, token_user, identity, len(identity), byref(wintypes.DWORD())))
    check(kernel.CloseHandle(token))
    user = ctypes.c_void_p.from_buffer(identity)
    owned = []
    for path in map(str, paths):
        if prepare:
            error = security.SetNamedSecurityInfoW(path, file_object, owner_information, user, None, None, None)
            check(error == 0, error)
        owner, descriptor = ctypes.c_void_p(), ctypes.c_void_p()
        error = security.GetNamedSecurityInfoW(path, file_object, owner_information, byref(owner),
                                               None, None, None, byref(descriptor))
        check(error == 0, error)
        owned.append(bool(security.EqualSid(owner, user)))
        kernel.LocalFree(descriptor)
    if prepare:
        assert all(owned), (paths, owned)
    return owned


def assert_unused(folder):
    import _winapi
    share_nothing, backup_semantics = 0, 0x02000000
    _winapi.CloseHandle(_winapi.CreateFile(str(folder), _winapi.GENERIC_READ, share_nothing, 0, _winapi.OPEN_EXISTING,
                                           backup_semantics, 0))


def install(location=reserved, version=old, binary=previous):
    global exe, cache
    folder = root / location
    folder.mkdir(parents=True, exist_ok=True)
    exe = folder / program
    cache = folder / (".sosie" + suffix)
    shutil.copyfile(binary, exe)
    exe.chmod(0o755)
    cache.write_bytes(assets[archive(version)])
    requests.clear()
    if windows:
        windows_owners(folder.parent, folder, exe, cache, prepare=True)


def pair():
    return [(digest(p.read_bytes()), p.stat().st_ino, p.stat().st_mtime_ns) for p in (exe, cache)]


@contextlib.contextmanager
def foreign_module():
    if not windows or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        yield
        return
    folder = Path(os.environ["ProgramFiles"]) / "WindowsPowerShell/Modules/sosie-fixture"
    folder.mkdir()
    try:
        (folder / "sosie-fixture.psm1").write_text("function Join-Path { throw 'foreign module' }\n")
        yield
    finally:
        shutil.rmtree(folder)


def outdated():
    return exe.parent / ".sosie.old.exe"


def quote(path):
    return "'" + str(path).replace("'", "''") + "'"


def powershell(command, **extra):
    system = Path(os.environ["SystemRoot"]) / "System32"
    shell = system / "WindowsPowerShell/v1.0"
    environment = dict(SystemRoot=os.environ["SystemRoot"], PATH=str(system), PSModulePath=str(shell / "Modules"),
                       PROCESSOR_ARCHITECTURE="AMD64", PATHEXT=".EXE", TEMP=home, TMP=home, **extra)
    modules = ", ".join(f'"$PSHOME/Modules/Microsoft.PowerShell.{name}"'
                        for name in ("Management", "Utility", "Security", "LocalAccounts"))
    process = subprocess.Popen([shell / "powershell.exe", "-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                                "Bypass", "-Command", f"Import-Module {modules}; {command}"], cwd=root, env=environment,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        out, err = process.communicate(timeout=90)
    except subprocess.TimeoutExpired:
        subprocess.run([system / "taskkill.exe", "/F", "/T", "/PID", str(process.pid)], check=True)
        raise AssertionError("PowerShell ran for 90 seconds", process.communicate(), requests, os.listdir(exe.parent))
    assert process.returncode == 0, (out, err)
    return out.splitlines()[-1]


def signed_in(line):
    name, password = account
    out, err = (Path(home) / stream for stream in ("stdout", "stderr"))
    status = powershell(f"""$password = ConvertTo-SecureString $env:SECRET -AsPlainText -Force
        $user = [Management.Automation.PSCredential]::new('.\\{name}', $password)
        $process = Start-Process cmd.exe {quote(f'/d /c "{line}"')} -Credential $user -LoadUserProfile `
            -WorkingDirectory $env:SystemRoot -Wait -PassThru `
            -RedirectStandardOutput {quote(out)} -RedirectStandardError {quote(err)}
        $process.ExitCode""", SECRET=password)
    return subprocess.CompletedProcess(line, int(status), out.read_text(), err.read_text())


def sign_up(name, group):
    global account, root
    account = name, secrets.token_urlsafe(24) + "aA1!"
    powershell(f"""$password = ConvertTo-SecureString $env:SECRET -AsPlainText -Force
        New-LocalUser {name} -Password $password
        Add-LocalGroupMember -SID {group} -Member {name}""", SECRET=account[1])
    assert signed_in("ver").returncode == 0
    root = Path.home().parent / name / "AppData/Local"


def own(owner, *paths):
    for path in paths:
        subprocess.run(["icacls", path, "/setowner", owner], check=True, stdout=subprocess.DEVNULL)


def invoke(*args, status=0):
    if account:
        settings = f"set SOSIE_TEST_ROOT={root}&& set SOSIE_TEST_PORT={server.server_port}"
        out = signed_in(f"{settings}&& {exe} {' '.join(args)}")
    else:
        out = subprocess.run([exe, *args], cwd=root, env=env, capture_output=True, text=True, timeout=90)
    assert out.returncode == status, (args, out.returncode, out.stdout, out.stderr, requests)
    if status:
        assert not out.stdout and out.stderr, out
    return out


def start():
    return subprocess.Popen([exe, "update"], cwd=root, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)


def blocked(process):
    notice = process.stderr.readline()
    assert "waiting up to 30 seconds" in notice, (notice, process.communicate(timeout=90))
    return process


def staged_program(process):
    while process.poll() is None:
        for path in exe.parent.glob(".sosie-update-*/latest/sosie.exe"):
            return path
        time.sleep(0.01)
    raise AssertionError(process.communicate())


def finish(process):
    out, err = process.communicate(timeout=90)
    return subprocess.CompletedProcess(process.args, process.returncode, out, err)


def deny(path, right):
    user = os.environ["USERNAME"]
    subprocess.run(["icacls", path, "/deny", f"{user}:({right})"], check=True, stdout=subprocess.DEVNULL)
    return lambda: subprocess.run(["icacls", path, "/remove:d", user], check=True, stdout=subprocess.DEVNULL)


def chain():
    path = exe
    outs = []
    for args in (["update"], ["resolve", "draft.json", "resolved.json"], ["render", "resolved.json", "preview"]):
        outs.append(subprocess.run([path, *args], cwd=root, env=env, capture_output=True, text=True, timeout=90))
        if outs[-1].returncode:
            break
    return outs


def strays():
    return [path for path in exe.parent.iterdir()
            if path.name not in (program, cache.name, ".sosie.lock", ".sosie.old.exe") and path.suffix != ".saved"]


def verify(version, expected, result=None):
    result = result or invoke("update")
    assert result.stdout == f"sosie {version} {exe}\n", result
    assert ".sosie-update" not in result.stderr
    assert requests == expected, requests
    assert not strays(), strays()
    assert (exe.parent / ".sosie.lock").exists() == windows
    requests.clear()


def rejected(status, expected):
    before = pair()
    out = invoke("update", status=status)
    assert pair() == before, out
    assert requests == expected, (out, requests)
    assert not strays(), strays()
    requests.clear()
    return out


package(old, previous)
package(latest, current)
server = ThreadingHTTPServer(("127.0.0.1", 0), Releases)
endpoint = f"http://127.0.0.1:{server.server_port}/releases"
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory(dir=scratch, prefix="update with spaces and o'quotes ") as home:
    root = Path(home).resolve()
    decoy = root / "decoy"
    decoy.mkdir()
    (decoy / program).write_bytes(b"#!/bin/sh\nexit 77\n")
    (decoy / program).chmod(0o755)
    hook = root / "startup"
    hook.write_text('touch "inherited-hook"\nexit 77\n')
    env = dict(SOSIE_TEST_ROOT=str(root), SOSIE_TEST_PORT=str(server.server_port),
               SOSIE_INSTALL_DIR=str(decoy), SOSIE_RELEASES_URL=f"{endpoint}/wrong",
               SOSIE_VERSION="0.0.1", SOSIE_CACHE_ONLY="1", PATH=str(decoy),
               GH_TOKEN="fixture", GITHUB_TOKEN="fixture", CURL_HOME=str(decoy),
               BASH_ENV=str(hook), ENV=str(hook), HTTPS_PROXY="http://127.0.0.1:1",
               HOME=str(root), LOCALAPPDATA=str(root), TMPDIR=home, TEMP=home, TMP=home)
    if windows:
        import winreg

        def user_path():
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as key:
                try:
                    return winreg.QueryValueEx(key, "Path")
                except FileNotFoundError:
                    return None

        before_path = user_path()
        env["SystemRoot"] = os.environ["SystemRoot"]
    install()
    before = pair()
    for args in (["update", "--help"], ["help", "update"]):
        assert invoke(*args).stdout.startswith("Usage: sosie update\n")
    invoke("update", "--latest", status=2)
    invoke("update", "resolve", status=2)
    assert not requests and before == pair()
    release = old
    verify(old, [lookup, sums(old)])
    assert pair() == before
    print("current: fresh sums, no archive, same files", flush=True)
    (root / "draft.json").write_text(json.dumps({"repo": "stickerdaniel/sosie-canary", "body": "Hello"}))
    for args in (["resolve", "draft.json", "resolved.json"], ["render", "resolved.json", "preview"]):
        assert f"prior fixture image {old}" in invoke(*args, status=1).stderr
    assert not (root / "resolved.json").exists() and not list(root.glob("preview-*"))
    release = latest
    outs = chain()
    assert [out.returncode for out in outs] == [0, 0, 0], outs
    update, resolved, rendered = outs
    verify(latest, [lookup, sums(latest), archive(latest), sums(old)], update)
    assert resolved.stdout == "resolved.json\n", resolved
    assert rendered.stdout == "preview-light.webp\npreview-dark.webp\n", rendered
    assert invoke("--version").stdout == f"sosie {latest}\n"
    assert exe.read_bytes() == current.read_bytes()
    assert cache.read_bytes() == assets[archive(latest)]
    if windows:
        assert all(windows_owners(exe, cache))
        assert outdated().read_bytes() == previous.read_bytes()
    assert json.loads((root / "resolved.json").read_text())["kind"] == "markdown"
    for theme in ("light", "dark"):
        assert (root / f"preview-{theme}.webp").read_bytes()[8:12] == b"WEBP"
    (root / "resolved.json").unlink()
    for image in root.glob("preview-*.webp"):
        image.unlink()
    print(f"{target}: cold {old} -> {latest}, then resolve and render at one absolute path, two WebP files", flush=True)
    before = pair()
    with foreign_module():
        verify(latest, [lookup, sums(latest)])
    assert pair() == before
    if windows:
        assert not outdated().exists()
    assert (decoy / program).read_bytes() == b"#!/bin/sh\nexit 77\n"
    print("warm: fresh sums, no archive, same files", flush=True)

    fetch_latest = [lookup, sums(latest), archive(latest)]
    upgrade = [*fetch_latest, sums(old)]
    release = old
    rejected(2, [lookup, sums(old), archive(old)])
    out, = chain()
    assert out.returncode == 2 and "downgrade" in out.stderr, out
    assert not (root / "resolved.json").exists() and not list(root.glob("preview-*"))
    requests.clear()
    release = latest
    (root / "draft.json").write_text("{")
    _, out = chain()
    assert out.returncode == 2 and "draft.json" in out.stderr, out
    assert not list(root.glob("preview-*"))
    requests.clear()
    cache.write_bytes(b"damaged")
    rejected(2, fetch_latest)
    install(default)
    cache.write_bytes(b"damaged")
    rejected(1, upgrade)
    print("damaged current and previous caches: refused, no pinned download", flush=True)

    install(default)
    good = assets.copy()
    for manifest in (b"", 2 * good[sums(latest)]):
        assets[sums(latest)] = manifest
        rejected(1, [lookup, sums(latest)])
    assets = good.copy()
    assets[archive(latest)] = b"bad digest"
    rejected(1, fetch_latest)
    assets = good.copy()
    del assets[sums(latest)]
    rejected(1, [lookup, sums(latest)])
    package(latest, previous)
    rejected(1, fetch_latest)
    release = old
    package(old, nonzero)
    rejected(1, [lookup, sums(old), archive(old)])
    assets = good.copy()
    release = "9.11.0-rc.1"
    rejected(1, [lookup])
    release = latest
    assets[sums(old)] = b""
    rejected(1, upgrade)
    assets = good.copy()
    print("downgrade, digest, network, candidate version and exit failures preserved both files", flush=True)

    for field in (exe, cache):
        alias = root / "alias"
        os.link(field, alias)
        rejected(2, [])
        alias.unlink()
    lock = exe.parent / ".sosie.lock"
    if windows:
        lock.unlink(missing_ok=True)
        other = root / "other"
        other.write_bytes(b"untouched")
        os.link(other, lock)
        rejected(2, [])
        assert other.read_bytes() == b"untouched" and other.samefile(lock)
        lock.unlink()
        assert_unused(exe.parent)
        install("real")
        env["SOSIE_TEST_ROOT"] = str(root / "redirected")
        folder = root / "redirected" / default
        folder.parent.mkdir(parents=True)
        subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", folder, exe.parent], check=True)
        exe, cache = folder / exe.name, folder / cache.name
        rejected(2, [])
        folder.rmdir()
        env["SOSIE_TEST_ROOT"] = str(root)
        install(default)
    else:
        for field in (exe, cache):
            saved = field.with_suffix(".saved")
            field.rename(saved)
            field.symlink_to(saved)
            rejected(2, [])
            field.unlink()
            saved.rename(field)
        lock.symlink_to(root / "absent")
        rejected(1, [])
        lock.unlink()
        folder = exe.parent
        saved = root / "real"
        folder.rename(saved)
        folder.symlink_to(saved)
        rejected(2, [])
        folder.unlink()
        saved.rename(folder)
    cache.unlink()
    invoke("update", status=2)
    assert not requests and not cache.exists()
    install("custom")
    rejected(2, [])
    install(default, binary=production)
    rejected(2, [])
    print("ineligible paths, links, missing cache and spoofed user root: no requests", flush=True)
    install(default, old, nonzero)
    release = old
    rejected(2, [lookup, sums(old)])
    release = latest
    rejected(2, upgrade)
    print("same-version drift and mismatching prior image refused", flush=True)

    install(default)
    release = old
    waiting.clear()
    resume.clear()
    with concurrent.futures.ThreadPoolExecutor() as pool:
        first = pool.submit(invoke, "update")
        try:
            assert waiting.wait(30)
            foreign = exe.parent / f".sosie-{'a' * 32}.txt"
            foreign.write_bytes(b"x")
            active = strays()
            busy = invoke("update", status=1)
            assert "busy" in busy.stderr and requests == [lookup], busy
            assert strays() == active, active
        finally:
            resume.set()
        first.result()
    assert foreign.exists() != windows
    foreign.unlink(missing_ok=True)
    assert requests == [lookup, sums(old)]
    print("concurrent update: second process reported busy before lookup", flush=True)

    requests.clear()
    waiting.clear()
    resume.clear()
    with concurrent.futures.ThreadPoolExecutor() as pool:
        first = pool.submit(invoke, "update", status=2)
        try:
            assert waiting.wait(30)
            replacement = root / "replacement"
            shutil.copyfile(cache, replacement)
            if windows:
                windows_owners(replacement, prepare=True)
            replacement.replace(cache)
        finally:
            resume.set()
        assert "installation" in first.result().stderr
    assert requests == [lookup, sums(old)]
    print("intervening cache replacement rejected under lock", flush=True)

    release = latest
    for fault in ("image", "rollback", "restore") if windows else ("image", "rollback"):
        install(default)
        env["SOSIE_TEST_FAULT"] = fault
        result = invoke("update", status=1)
        del env["SOSIE_TEST_FAULT"]
        assert requests == upgrade
        leftovers = list(exe.parent.glob(".sosie-update-*"))
        if fault == "restore":
            assert not exe.exists() and outdated().read_bytes() == previous.read_bytes()
            assert not leftovers and cache.read_bytes() == assets[archive(old)]
            hint = next(line for line in result.stderr.splitlines() if line.startswith("sosie: repair "))
            command = hint.split(" in PowerShell: ", 1)[1]
            fetch = "(irm https://sosie.page/install.ps1)"
            assert command.count(fetch) == 1 and str(outdated()) in result.stderr, result
            official = root / "official.ps1"
            official.write_text(installer.read_text().replace("https://github.com/stickerdaniel/sosie/releases", endpoint))
            requests.clear()
            installed = powershell(command.replace(fetch, f"(Get-Content -Raw -LiteralPath {quote(official)})"),
                                   SOSIE_VERSION=old, SOSIE_RELEASES_URL=f"{endpoint}/wrong")
            assert installed == f"sosie {latest}", installed
            assert requests == fetch_latest and exe.read_bytes() == current.read_bytes() and not outdated().exists()
            requests.clear()
            print("failed restore: kept the old image, printed repair command, installer repaired", flush=True)
            continue
        assert exe.read_bytes() == previous.read_bytes()
        if windows:
            assert not outdated().exists()
        if fault == "image":
            assert not leftovers
            assert cache.read_bytes() == assets[archive(old)]
            assert "Restored" in result.stderr
            if windows:
                assert all(windows_owners(exe, cache))
            requests.clear()
            release = old
            verify(old, [lookup, sums(old)])
            print("warm after rollback: original release verified without archive download", flush=True)
            release = latest
        else:
            recovery, = leftovers
            backup = recovery / "original"
            assert backup.read_bytes() == assets[archive(old)]
            if windows:
                assert all(windows_owners(backup))
            assert str(backup) in result.stderr
            if windows:
                invoke("update", status=1)
                assert backup.exists()
            shutil.rmtree(recovery)
    print("failed image publication restored cache or reported intact recovery copy", flush=True)
    if windows:
        def upgraded(process):
            verify(latest, upgrade, finish(process))
            assert exe.read_bytes() == current.read_bytes() and cache.read_bytes() == assets[archive(latest)]

        for name in (cache.name, program):
            install(default)
            with open(exe.parent / name, "rb"):
                process = blocked(start())
            upgraded(process)
        install(default)
        process = start()
        with open(staged_program(process), "rb"):
            blocked(process)
        upgraded(process)
        print("archive, program and new program in use: update waited and finished", flush=True)

        install(default)
        before = pair()
        with open(cache, "rb"):
            process = blocked(start())
            staged, = exe.parent.glob(".sosie-update-*/latest/sosie.exe")
            for mode in ("rb", "r+b"):
                try:
                    staged.open(mode).close()
                except PermissionError:
                    continue
                raise AssertionError(f"the new program opens as {mode} during the wait")
            staged.rename(staged.with_name("moved"))
            shutil.copyfile(previous, staged)
        result = finish(process)
        assert result.returncode == 2 and "unchanged release candidate" in result.stderr, result
        assert pair() == before and requests == upgrade and not strays()
        requests.clear()

        process = start()
        with open(staged_program(process), "rb"):
            blocked(process)
            while process.poll() is None:
                assert exe.exists() and not outdated().exists(), "the installed program moved during the wait"
        result = finish(process)
        assert result.returncode == 1 and "still has a file" in result.stderr, result
        assert pair() == before and requests == upgrade, requests
        blocked_folder, = strays()
        assert f"could not clean up {blocked_folder}" in result.stderr, result
        shutil.rmtree(blocked_folder)
        requests.clear()
        print("new program in use for 30 seconds: the installed program stayed in place", flush=True)

        with open(exe, "rb"):
            process = blocked(start())
            process.kill()
            process.communicate()
        assert strays()
        requests.clear()
        verify(latest, upgrade)
        print("stopped during the wait: next update works and removes the leftovers", flush=True)

        def plant(name, *inside):
            path = exe.parent.joinpath(name, *inside)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"x")
            return path

        names = lambda: {path.name for path in strays()}
        number = "0123456789abcdef" * 2
        outside = root / "outside"
        outside.mkdir()
        (outside / "untouched").write_bytes(b"x")
        kept = {f".sosie-{number}.zip.bak", f".sosie-{number[1:]}.zip", f".sosie-{number[1:]}G.exe", f".sosie-{number}.dll",
                "sosie.exe~RFxyz.TMP", ".sosie-update-12a", ".sosie-update-7", "notes.txt"}
        for name in kept:
            plant(name)
        for name in (".sosie-update-012", ".sosie-update-4294967296", f".sosie-1{number[1:]}.zip"):
            plant(name, "untouched")
            kept.add(name)
        subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", exe.parent / ".sosie-update-99", outside], check=True)
        kept.add(".sosie-update-99")
        for ending in ("zip", "old.zip", "exe", "txt"):
            plant(f".sosie-{number}.{ending}")
        plant("sosie.exe~RF2ef48.TMP")
        plant(".sosie-update-4712", "latest", program)
        plant(f".sosie-update-{os.getpid()}", "original")
        opened = plant(f".sosie-2{number[1:]}.txt"), plant(".sosie-update-4716", "latest", "open")
        beside = plant(".sosie-update-4716", "latest", "beside")
        running = exe.parent / f".sosie-3{number[1:]}.exe"
        shutil.copyfile(Path(os.environ["SystemRoot"]) / "System32/ping.exe", running)
        ping = subprocess.Popen([running, "-n", "120", "127.0.0.1"], stdout=subprocess.DEVNULL, cwd=root)
        with open(opened[0], "rb"), open(opened[1], "rb"):
            result = finish(start())
        ping.kill()
        ping.wait()
        assert result.returncode == 0 and not result.stderr, result
        assert names() == kept | {opened[0].name, ".sosie-update-4716", running.name}, names()
        assert beside.exists() and opened[1].exists(), "a folder in use lost a file"
        process = start()
        for number in (1, process.pid, 99999):
            plant(f".sosie-update-{number}", "original")
        assert finish(process).returncode == 0
        assert names() == kept, names()
        assert [path.name for path in outside.iterdir()] == ["untouched"]
        os.rmdir(exe.parent / ".sosie-update-99")
        for path in strays():
            shutil.rmtree(path) if path.is_dir() else path.unlink()
        requests.clear()
        print("leftovers of stopped runs removed, similar names, links and files in use kept", flush=True)

        install(default)
        allow = deny(cache, "DE"), deny(cache.parent, "DC")
        try:
            result = rejected(1, upgrade)
        finally:
            for undo in allow:
                undo()
        assert "os error 5" in result.stderr and "waiting" not in result.stderr, result
        verify(latest, upgrade)
        print("exchanged program and missing permission: refused, next update works", flush=True)

        install(default)
        verify(latest, upgrade)
        assert outdated().read_bytes() == previous.read_bytes()
        assert powershell(f"& {quote(installer)} -NoPath", SOSIE_RELEASES_URL=endpoint,
                          SOSIE_INSTALL_DIR=str(exe.parent), SOSIE_VERSION=old) == f"sosie {old}"
        assert requests == [sums(old), archive(old)], requests
        requests.clear()
        assert invoke("--version").stdout == f"sosie {old}\n" and not outdated().exists()
        assert f"prior fixture image {old}" in invoke("resolve", "draft.json", "resolved.json", status=1).stderr
        print("installer pin after update: pinned image runs, outdated image removed", flush=True)
    install(default)
    reader, writer = os.pipe()
    os.close(reader)
    with os.fdopen(writer, "wb") as closed:
        report = subprocess.run([exe, "update"], env=env, cwd=root, stdout=closed,
                                stderr=subprocess.PIPE, text=True, timeout=90)
    assert report.returncode == 1 and "verified sosie" in report.stderr, report
    assert exe.read_bytes() == current.read_bytes() and requests == upgrade
    requests.clear()
    verify(latest, [lookup, sums(latest)])
    if windows:
        assert before_path == user_path()
    print("closed stdout: reported committed upgrade, next verification warm", flush=True)

    if windows and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted":
        administrators, system = "*S-1-5-32-544", "*S-1-5-18"
        sign_up("sosie-user", "S-1-5-32-545")
        install(default)
        paths = exe.parent.parent, exe.parent, exe, cache
        own(administrators, *paths)
        assert "installation owner" in rejected(2, []).stderr
        own("sosie-user", *paths)
        verify(latest, upgrade)
        print("new user: own install updated, install of an administrator refused", flush=True)

        sign_up("sosie-admin", "S-1-5-32-544")
        install(default)
        paths = exe.parent.parent, exe.parent, exe, cache
        own(administrators, *paths)
        verify(latest, upgrade)
        for path in (*paths, root):
            own(system, path)
            assert "installation owner" in rejected(2, []).stderr, path
            own(administrators, path)
        print("administrator: install from an elevated window updated, install of the system refused", flush=True)
server.shutdown()
server.server_close()
