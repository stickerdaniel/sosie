import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const OTHER = "fedcba9876543210fedcba9876543210fedcba98";
const URL = "https://github.com/stickerdaniel/sosie/actions/runs/1";

const GH = `#!/usr/bin/env bash
filter=.
for ((i = 1; i < $#; i++)); do
  if [ "\${!i}" = --jq ]; then j=$((i + 1)); filter="\${!j}"; fi
done
case "$1 $2" in
  "release view") name=release ;;
  "api repos/{owner}/{repo}/commits/v0.7.0") name=tag ;;
  "api repos/{owner}/{repo}/actions/workflows/ci.yml/runs?head_sha=${COMMIT}&event=push&per_page=1") name=ci ;;
  *) echo "unexpected call: $*" >&2; exit 1 ;;
esac
echo call >> "$STUB/$name.calls"
answer="$(sed -n "$(wc -l < "$STUB/$name.calls")p" "$STUB/$name")"
[ -n "$answer" ] || answer="$(tail -1 "$STUB/$name")"
case "$answer" in
  "{"*) jq -r "$filter" <<< "$answer" ;;
  *) echo "$answer" >&2; exit 1 ;;
esac
`;

function run(script, args, answers) {
  const dir = mkdtempSync(join(tmpdir(), "sosie-gate-"));
  try {
    writeFileSync(join(dir, "gh"), GH);
    writeFileSync(join(dir, "sleep"), '#!/bin/sh\necho "$1" >> "$STUB/sleeps"\n');
    for (const name of ["gh", "sleep"]) chmodSync(join(dir, name), 0o755);
    for (const [name, lines] of Object.entries(answers)) {
      writeFileSync(join(dir, name), lines.map((line) => `${typeof line === "string" ? line : JSON.stringify(line)}\n`).join(""));
    }
    const env = { ...process.env, PATH: `${dir}:${process.env.PATH}`, STUB: dir };
    const { status, stdout, stderr } = spawnSync(join(here, script), args, { encoding: "utf8", env });
    const sleeps = existsSync(join(dir, "sleeps")) ? readFileSync(join(dir, "sleeps"), "utf8").trim().split("\n").map(Number) : [];
    return { status, stdout, stderr, waited: sleeps.reduce((sum, seconds) => sum + seconds, 0) };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const NO_RELEASE = "release not found";
const NO_TAG = "gh: No commit found for SHA: v0.7.0 (HTTP 422)";
const BAD_GATEWAY = "gh: HTTP 502";
const gate = (release, tag) => run("gate.sh", ["0.7.0", COMMIT], { release: [release], tag: [tag] });

test("gate builds a version that has no published release", () => {
  const draft = { isDraft: true, assets: [] };
  const cases = [
    ["no release and no tag", NO_RELEASE, NO_TAG],
    ["a draft on the same commit", draft, { sha: COMMIT }],
    ["a tag on the same commit without a release", NO_RELEASE, { sha: COMMIT }],
  ];
  for (const [label, release, tag] of cases) {
    const { status, stdout, stderr } = gate(release, tag);
    assert.deepEqual([status, stdout], [0, "published=false\n"], `${label}: ${stderr}`);
  }
});

test("gate ends the run of a published version, also from a later commit", () => {
  for (const sha of [COMMIT, OTHER]) {
    const { status, stdout, stderr } = gate({ isDraft: false, assets: [] }, { sha });
    assert.deepEqual([status, stdout], [0, "published=true\n"], stderr);
  }
});

test("gate stops when the tag is on another commit", () => {
  for (const release of [NO_RELEASE, { isDraft: true, assets: [] }]) {
    const { status, stdout, stderr } = gate(release, { sha: OTHER });
    assert.deepEqual([status, stdout], [1, ""]);
    assert.match(stderr, new RegExp(`v0\\.7\\.0 points at ${OTHER}`));
  }
});

test("gate stops when GitHub gives no clear answer", () => {
  for (const [release, tag] of [[BAD_GATEWAY, NO_TAG], [NO_RELEASE, BAD_GATEWAY]]) {
    const { status, stdout, stderr } = gate(release, tag);
    assert.deepEqual([status, stdout], [1, ""]);
    assert.match(stderr, /HTTP 502/);
  }
});

const ci = (status, conclusion = null) => ({ workflow_runs: [{ status, conclusion, html_url: URL }] });
const NO_RUN = { workflow_runs: [] };
const GREEN = ci("completed", "success");
const wait = (minutes, ...answers) => run("wait-ci.sh", [COMMIT, String(minutes)], { ci: answers });

test("the ci wait passes a green run at once", () => {
  const { status, waited, stderr } = wait(60, GREEN);
  assert.deepEqual([status, waited], [0, 0], stderr);
});

test("the ci wait stops at a red or cancelled run and names its link", () => {
  for (const conclusion of ["failure", "cancelled", "timed_out"]) {
    const { status, waited, stderr } = wait(60, ci("in_progress"), ci("completed", conclusion), GREEN);
    assert.deepEqual([status, waited], [1, 60]);
    assert.match(stderr, new RegExp(`not green: completed ${conclusion} ${URL}`));
  }
});

test("the ci wait outlasts a late, slow run and a failed request", () => {
  const slow = [NO_RUN, ci("queued"), BAD_GATEWAY, ...Array(56).fill(ci("in_progress")), GREEN];
  const { status, waited, stderr } = wait(60, ...slow);
  assert.deepEqual([status, waited], [0, 59 * 60], stderr);
});

test("the ci wait gives up after its minutes", () => {
  const running = wait(60, ci("in_progress"));
  assert.deepEqual([running.status, running.waited], [1, 3600]);
  assert.match(running.stderr, new RegExp(`after 60 minutes: in_progress null ${URL}`));
  const missing = wait(60, NO_RUN);
  assert.deepEqual([missing.status, missing.waited], [1, 3600]);
  assert.match(missing.stderr, /after 60 minutes: no run/);
});

test("a dry run asks once", () => {
  assert.deepEqual([wait(0, GREEN).status, wait(0, ci("in_progress"), GREEN).status], [0, 1]);
});
