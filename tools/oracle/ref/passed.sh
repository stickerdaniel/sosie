#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: passed.sh <reference image>}"
id="$(docker image inspect "$image" --format '{{.Id}}')"
host="$(uname -n)"
record="$(node -e '
const { readdirSync, readFileSync } = require("node:fs");
const [dir, id, host] = process.argv.slice(1);
const passed = (path) => {
  try {
    const v = JSON.parse(readFileSync(path, "utf8"));
    return v.ok === true && v.image === id && v.host === host;
  } catch {
    return false;
  }
};
let runs = [];
try {
  runs = readdirSync(dir).sort();
} catch {}
const hit = runs.map((r) => `${dir}/${r}/verify.json`).filter(passed).pop();
if (hit) console.log(hit);
' "target/verify/${id#sha256:}" "$id" "$host")"
if [ -z "$record" ]; then
  echo "no passing tools/oracle/ref/verify.sh record for $id on $host; run it first" >&2
  exit 1
fi
echo "$record"
