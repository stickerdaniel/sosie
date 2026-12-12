#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: icu-dicts.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$root/assets/chromium/icu"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

docker run --rm --platform linux/amd64 -v "$stage:/out" "$image" \
  sh -c 'cp "$(find / -name icudtl.dat -path "*chrom*" 2>/dev/null | head -1)" /out/icudtl.dat'
mkdir -p "$out"
python3 - "$stage/icudtl.dat" "$out" <<'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
toc = struct.unpack_from("<H", data, 0)[0]
count = struct.unpack_from("<I", data, toc)[0]
entries = []
for i in range(count):
    name_at, data_at = struct.unpack_from("<II", data, toc + 4 + 8 * i)
    name = data[toc + name_at : data.index(b"\0", toc + name_at)].decode()
    entries.append((toc + data_at, name))
entries.sort()
ends = [at for at, _ in entries[1:]] + [len(data)]
for (at, name), end in zip(entries, ends):
    file = name.rsplit("/", 1)[-1]
    if file in ("thaidict.dict", "laodict.dict"):
        open(f"{sys.argv[2]}/{file}", "wb").write(data[at:end])
        print(name, end - at)
PY
