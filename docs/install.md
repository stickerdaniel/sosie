# Install sosie

Interactive: [install the latest stable release](../README.md#manual-install). The default directory is `~/.local/bin` or `%LOCALAPPDATA%\sosie\bin` on Windows. Set `SOSIE_INSTALL_DIR` to change it.

Each run checks the release and its `SHA256SUMS`. The installer reuses a matching executable and downloads the archive only if the cached copy is missing or fails verification.

## Update

Run `sosie update` to move an install from the official installer to the latest stable release, for example before each automated run. The command checks the running executable and the archive the installer cached against GitHub Releases. It prints the verified version and the absolute path.

Chain the run, so it stops when the update fails. In `sh`:

```sh
sosie update && sosie preview body.md --repo owner/name
```

In PowerShell:

```powershell
sosie update; if ($?) { sosie preview body.md --repo owner/name }
```

Outside `PATH`, run the executable by its absolute path, such as `~/.local/share/sosie/latest/sosie update`.

`sosie update` updates an install only in these directories:

- macOS and Linux: `~/.local/bin` or `~/.local/share/sosie/latest`
- Windows: `%LOCALAPPDATA%\sosie\bin` or `%LOCALAPPDATA%\sosie\latest`

For an install by hand or in another location, such as your own `SOSIE_INSTALL_DIR`, run the installer or use your package manager.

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
