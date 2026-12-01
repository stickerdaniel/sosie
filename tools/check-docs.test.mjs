import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { check } from "./check-docs.mjs";

function repo(files) {
  const root = mkdtempSync(join(tmpdir(), "check-docs-"));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return root;
}

const guide = "# Guide\n\n## Set up `cargo` twice\n\n## Set up `cargo` twice\n";

test("accepts links, fragments, images and picture sources that resolve", () => {
  const root = repo({
    "docs/guide.md": guide,
    "docs/a.png": "",
    "docs/b.png": "",
    "README.md": [
      "# Title",
      "[guide](docs/guide.md) [twice](docs/guide.md#set-up-cargo-twice-1) [top](#title)",
      "![a](docs/a.png) [https](https://example.com) [mail](mailto:a@b.c) [dir](docs/)",
      '<picture><source srcset="docs/b.png 2x, docs/a.png"><img src="docs/a.png"></picture>',
      "[ref]: docs/guide.md",
      "~~~sh\n[skipped](missing.md)\n~~~",
      "`[skipped](missing.md)`",
    ].join("\n"),
  });
  assert.deepEqual(check(root, ["README.md"]), []);
});

test("reports each dead path, fragment and image", () => {
  const root = repo({
    "docs/guide.md": guide,
    "README.md": [
      "# Title",
      "[gone](docs/gone.md)",
      "[bad](docs/guide.md#nowhere)",
      "[self](#missing)",
      "![img](docs/missing.png)",
      '<source srcset="docs/dark.png">',
      "[ref]: docs/old.md",
      "[up](../outside.md)",
    ].join("\n"),
  });
  assert.deepEqual(check(root, ["README.md", "SECURITY.md"]).sort(), [
    "README.md: docs/gone.md points at missing docs/gone.md",
    "README.md: docs/guide.md#nowhere names no heading in docs/guide.md",
    "README.md: #missing names no heading in README.md",
    "README.md: docs/missing.png points at missing docs/missing.png",
    "README.md: docs/old.md points at missing docs/old.md",
    "README.md: docs/dark.png points at missing docs/dark.png",
    "README.md: ../outside.md leaves the repository",
    "SECURITY.md: file missing",
  ].sort());
});
