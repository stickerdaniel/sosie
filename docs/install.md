# Install sosie

Interactive: [install the latest stable release](../README.md#manual-install). The default directory is `~/.local/bin` or `%LOCALAPPDATA%\sosie\bin` on Windows. Set `SOSIE_INSTALL_DIR` to change it.

Each run checks the release and its `SHA256SUMS`. The installer reuses a matching executable and downloads the archive only if the cached copy is missing or fails verification.

## Before each run

Run the full block before each automated use, replacing `--version` with your arguments. Reserve the directory exclusively for the official installer’s default latest stable release. Use other directories for manual installs, source builds, specific versions and any other tools that write files.

Download the full script first because `curl | sh` can hide a failed download.

On macOS and Linux:

```sh
(
  unset SOSIE_VERSION SOSIE_RELEASES_URL &&
  export SOSIE_INSTALL_DIR="$HOME/.local/share/sosie/latest" &&
  installer=$(curl -q -fsSL https://sosie.page/install) &&
  test -n "$installer" &&
  sh -c "$installer" >&2 &&
  "$SOSIE_INSTALL_DIR/sosie" --version
)
```

Windows: save as `latest.ps1` and run `powershell.exe -NoProfile -File latest.ps1` or `pwsh -NoProfile -File latest.ps1`. `-NoPath` leaves your user `PATH` unchanged.

```powershell
$ErrorActionPreference = 'Stop'
$env:SOSIE_VERSION = $null
$env:SOSIE_RELEASES_URL = $null
$env:SOSIE_INSTALL_DIR = Join-Path $env:LOCALAPPDATA 'sosie\latest'
$installer = Invoke-RestMethod -Uri https://sosie.page/install.ps1
if ([string]::IsNullOrWhiteSpace($installer)) { throw 'Empty installer' }
& ([scriptblock]::Create($installer)) -NoPath
& (Join-Path $env:SOSIE_INSTALL_DIR 'sosie.exe') --version
exit $LASTEXITCODE
```

For offline use, run the installed `sosie` directly.

## By hand

In an empty directory, download `SHA256SUMS` and your platform's archive from the [latest release](https://github.com/stickerdaniel/sosie/releases/latest):

| Platform | Archive |
| --- | --- |
| macOS, Apple silicon | `sosie-<version>-darwin-arm64.tar.gz` |
| macOS, Intel | `sosie-<version>-darwin-x64.tar.gz` |
| Linux x86-64, glibc 2.35 or newer | `sosie-<version>-linux-x64.tar.gz` |
| Linux arm64, glibc 2.35 or newer | `sosie-<version>-linux-arm64.tar.gz` |
| Windows x86-64 | `sosie-<version>-win32-x64.zip` |

Apple silicon Mac, in that directory:

```sh
archive=$(awk '$2 ~ /^sosie-[0-9.]+-darwin-arm64[.]tar[.]gz$/ {print $2}' SHA256SUMS) &&
  test -f "$archive" &&
  grep -F "  $archive" SHA256SUMS | shasum -a 256 -c - &&
  tar -xzf "$archive" &&
  mkdir -p ~/.local/bin &&
  mv "${archive%.tar.gz}/sosie" ~/.local/bin/
```

GitHub attests each archive's build.

## Build from source

```sh
releases=https://github.com/stickerdaniel/sosie/releases
release=$(curl -q -fsS -o /dev/null -w '%{redirect_url}' "$releases/latest") &&
  tag=${release##*/} &&
  test "$release" = "$releases/tag/$tag" &&
  printf '%s\n' "$tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$' &&
  cargo install --git https://sosie.page/git --tag "$tag" --locked
```
