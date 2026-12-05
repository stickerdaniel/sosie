# Install sosie

## Install script

The script behind the [install commands](../README.md#install) puts the latest release into `~/.local/bin`, or `%LOCALAPPDATA%\sosie\bin` on Windows. It refuses an archive whose SHA-256 differs from the release's `SHA256SUMS`. `sh -s -- --version 0.2.0` or `SOSIE_VERSION=0.2.0` installs another release, and `SOSIE_INSTALL_DIR` sets the directory.

## By hand

Download your platform's archive and `SHA256SUMS` from the [latest release](https://github.com/stickerdaniel/sosie/releases/latest):

| Platform | Archive |
| --- | --- |
| macOS, Apple silicon | `sosie-<version>-darwin-arm64.tar.gz` |
| macOS, Intel | `sosie-<version>-darwin-x64.tar.gz` |
| Linux x86-64, glibc 2.35 or newer | `sosie-<version>-linux-x64.tar.gz` |
| Linux arm64, glibc 2.35 or newer | `sosie-<version>-linux-arm64.tar.gz` |
| Windows x86-64 | `sosie-<version>-win32-x64.zip` |

Then, on an Apple silicon Mac, in the folder with both files:

```sh
grep sosie-0.4.0-darwin-arm64.tar.gz SHA256SUMS | shasum -a 256 -c &&
  tar -xzf sosie-0.4.0-darwin-arm64.tar.gz &&
  mkdir -p ~/.local/bin &&
  mv sosie-0.4.0-darwin-arm64/sosie ~/.local/bin/
```

GitHub attests each archive's build.

## From source

To build the [v0.4.0 release](https://github.com/stickerdaniel/sosie/releases/tag/v0.4.0) with Rust and Cargo:

```sh
cargo install --git https://sosie.page/git --tag v0.4.0 --locked
```
