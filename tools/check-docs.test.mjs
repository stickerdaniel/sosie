import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { check, commands, install, installLines, outputs } from "./check-docs.mjs";

function repo(files) {
  const root = mkdtempSync(join(tmpdir(), "check-docs-"));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return root;
}

const guide = [
  "# Guide",
  "## Set up `cargo` twice",
  "## Set up `cargo` twice",
  "# foo",
  "# foo",
  "# foo-1",
  "## _Usage_",
  "Setext title\n------------",
  "## `_code_` name",
  "1. Step\n---",
  "## _Use `code` here_",
  "## [Read `cargo`](guide.md)",
  "## Vec<`T`>",
  "## Content <!-- omit in toc --><!-- markdownlint-disable -->",
  "## About \\<!-- literal --> and \\_x\\_",
  "## Before<!-- \\-->After",
  '## Tag<span title="`>hidden`">Code</span>',
  '## <span title="\\>hidden">Escape</span>',
  '## <span title="<!-- note -->hidden">Comment</span>',
].join("\n\n");

test("accepts links, fragments, images and picture sources that resolve", () => {
  const root = repo({
    "docs/guide.md": guide,
    "docs/a.png": "",
    "docs/b.png": "",
    "docs/a b.png": "",
    "docs/guide(1).md": "# Copy",
    "README.md": [
      "# Title",
      "[guide](docs/guide.md) [twice](docs/guide.md#set-up-cargo-twice-1) [top](#title)",
      "[third](docs/guide.md#foo-1-1) [usage](docs/guide.md#usage) [setext](docs/guide.md#setext-title)",
      "![a](docs/a.png) [https](https://example.com) [mail](mailto:a@b.c) [dir](docs/)",
      "[![a](docs/a.png)](docs/guide.md 'title') ![space](<docs/a b.png>) ![raw](docs/a.png?raw=true)",
      '<picture><source srcset="docs/b.png 2x, docs/a.png"><img src = "docs/a.png"></picture>',
      "[code](docs/guide.md#_code_-name) [parens](docs/guide(1).md)",
      '<picture><source media="(width > 600px)" srcset="docs/b.png"></picture>',
      "[use](docs/guide.md#use-code-here) [read](docs/guide.md#read-cargo) [vec](docs/guide.md#vect) [content](docs/guide.md#content-)",
      "[about](docs/guide.md#about----literal----and-_x_) [before](docs/guide.md#beforeafter)",
      "[tag](docs/guide.md#tagcode) [escape](docs/guide.md#escape) [comment](docs/guide.md#comment)",
      `<img alt='Example: width > 600, src="sample.png"' src="docs/a.png">`,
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
    "docs/a.png": "",
    "README.md": [
      "# Title",
      "[gone](docs/gone.md)",
      "[bad](docs/guide.md#nowhere) [emphasis](docs/guide.md#_usage_)",
      "[self](#missing) [fenced](#ghost)",
      "~~~html\n<a name=\"ghost\"></a>\n~~~",
      "![img](docs/missing.png)",
      "[![a](docs/a.png)](docs/linked.md 'title') ![space](<docs/no such.png>)",
      "<source srcset='docs/dark.png'> <img src = \"docs/spaced.png\">",
      "[ref]: docs/old.md",
      "[up](../outside.md)",
      "[parens](docs/guide.md(missing)) [list](docs/guide.md#1-step) [code](docs/guide.md#code-name)",
      "[use](docs/guide.md#_use-code-here_) [read](docs/guide.md#read-cargoguidemd) [vec](docs/guide.md#vec)",
      "[content](docs/guide.md#content----omit-in-toc------markdownlint-disable---) [about](docs/guide.md#about--and-x)",
      "[before](docs/guide.md#before-----after)",
      "[tag](docs/guide.md#taghiddencode) [escape](docs/guide.md#hiddenescape) [comment](docs/guide.md#hiddencomment)",
      '<picture><source media="(width > 600px)" srcset="docs/wide.png"></picture>',
    ].join("\n"),
  });
  assert.deepEqual(
    check(root, ["README.md", "SECURITY.md"]).sort(),
    [
      "README.md: docs/gone.md points at missing docs/gone.md",
      "README.md: docs/guide.md#nowhere names no heading in docs/guide.md",
      "README.md: docs/guide.md#_usage_ names no heading in docs/guide.md",
      "README.md: #missing names no heading in README.md",
      "README.md: #ghost names no heading in README.md",
      "README.md: docs/missing.png points at missing docs/missing.png",
      "README.md: docs/linked.md points at missing docs/linked.md",
      "README.md: docs/no such.png points at missing docs/no such.png",
      "README.md: docs/dark.png points at missing docs/dark.png",
      "README.md: docs/spaced.png points at missing docs/spaced.png",
      "README.md: docs/old.md points at missing docs/old.md",
      "README.md: ../outside.md leaves the repository",
      "README.md: docs/guide.md(missing) points at missing docs/guide.md(missing)",
      "README.md: docs/guide.md#1-step names no heading in docs/guide.md",
      "README.md: docs/guide.md#code-name names no heading in docs/guide.md",
      "README.md: docs/wide.png points at missing docs/wide.png",
      "README.md: docs/guide.md#_use-code-here_ names no heading in docs/guide.md",
      "README.md: docs/guide.md#read-cargoguidemd names no heading in docs/guide.md",
      "README.md: docs/guide.md#vec names no heading in docs/guide.md",
      "README.md: docs/guide.md#content----omit-in-toc------markdownlint-disable--- names no heading in docs/guide.md",
      "README.md: docs/guide.md#about--and-x names no heading in docs/guide.md",
      "README.md: docs/guide.md#before-----after names no heading in docs/guide.md",
      "README.md: docs/guide.md#taghiddencode names no heading in docs/guide.md",
      "README.md: docs/guide.md#hiddenescape names no heading in docs/guide.md",
      "README.md: docs/guide.md#hiddencomment names no heading in docs/guide.md",
      "SECURITY.md: file missing",
    ].sort(),
  );
});

test("accepts README commands that examples/commands.sh runs", () => {
  const root = repo({
    "examples/commands.sh": "sosie chart examples/in.json out\n\n# comment\nsosie render examples/r.json out --format png\n",
    "README.md": [
      "# Title",
      "```sh",
      "sosie --version",
      "sosie chart examples/in.json out",
      "```",
      "~~~",
      "  sosie render examples/r.json out --format png  ",
      "~~~",
    ].join("\n"),
  });
  assert.deepEqual(commands(root), []);
});

test("reports a README command on an example that examples/commands.sh does not run", () => {
  const root = repo({
    "examples/commands.sh": "sosie chart examples/in.json out\n",
    "README.md": "# Title\n\n```sh\nsosie chart examples/in.json out --width 646\n```\n",
  });
  assert.deepEqual(commands(root), ['README.md: "sosie chart examples/in.json out --width 646" is no command line of examples/commands.sh']);
});

test("checks no example command that the README shows only inline or in a comment", () => {
  const root = repo({
    "examples/commands.sh": "sosie chart examples/in.json out\n",
    "README.md": "# Title\n\nRun `sosie chart examples/other.json out`.\n\n<!--\n```sh\nsosie chart examples/other.json out\n```\n-->\n",
  });
  assert.deepEqual(commands(root), []);
});

const sha256 = (text) => createHash("sha256").update(text).digest("hex");

test("accepts README images that equal the outputs examples/expected.json records, and the banner", () => {
  const root = repo({
    "examples/expected.json": JSON.stringify({ "a-light.png": sha256("light"), "a-dark.png": sha256("dark") }),
    "docs/readme/a-light.png": "light",
    "docs/readme/a-dark.png": "dark",
    "docs/banner/banner-light.webp": "banner",
    "README.md": '<picture><source srcset="docs/banner/banner-dark.webp"><img src="./docs/banner/banner-light.webp"></picture> <picture><source srcset="./docs/readme/a-dark.png"><img src="/docs/readme/a-light.png"></picture> [license](LICENSE) [full size](docs/gallery/x.png) [linked][x] ![ci](https://example.com/badge.svg)\n\n[x]: docs/gallery/x.png',
  });
  assert.deepEqual(outputs(root), []);
});

test("reports a README image that differs from its output or names no output", () => {
  const root = repo({
    "examples/expected.json": JSON.stringify({ "a-light.png": sha256("light") }),
    "docs/readme/a-light.png": "stale",
    "docs/readme/b-light.png": "light",
    "README.md": "",
  });
  assert.deepEqual(outputs(root).sort(), [
    "docs/readme/a-light.png: differs from the output a-light.png in examples/expected.json",
    "docs/readme/b-light.png: examples/expected.json names no output b-light.png",
  ]);
});

test("reports a README image outside the checked outputs and the banner", () => {
  const root = repo({
    "examples/expected.json": JSON.stringify({ "a-light.png": sha256("light") }),
    "docs/readme/a-light.png": "light",
    "README.md": '<picture><source srcset="docs/gallery/x-dark.png"><img src="docs/readme/a-light.png"></picture>\n![y](docs/y.webp)\n![b](docs/banner/old/b.webp) ![n](docs/banner-light.webp)\n![e](docs/gallery/x%2Epng)\n![full][Ref  One] ![short]\n![short]: shown with a colon\n<!-- ![z](docs/z.png) -->\n`![c](docs/c.png)`\n\n[ref one]: docs/r.png\n[short]: <docs/s.png>\n[short]: docs/readme/a-light.png',
  });
  assert.deepEqual(outputs(root).sort(), [
    "README.md: docs/banner-light.webp is neither an output in docs/readme nor the banner in docs/banner",
    "README.md: docs/banner/old/b.webp is neither an output in docs/readme nor the banner in docs/banner",
    "README.md: docs/gallery/x%2Epng is neither an output in docs/readme nor the banner in docs/banner",
    "README.md: docs/gallery/x-dark.png is neither an output in docs/readme nor the banner in docs/banner",
    "README.md: docs/r.png is neither an output in docs/readme nor the banner in docs/banner",
    "README.md: docs/s.png is neither an output in docs/readme nor the banner in docs/banner",
    "README.md: docs/s.png is neither an output in docs/readme nor the banner in docs/banner",
    "README.md: docs/y.webp is neither an output in docs/readme nor the banner in docs/banner",
  ]);
});

const installation = {
  "Cargo.toml": '[workspace.package]\nversion = "1.2.4"\nrepository = "https://github.com/o/r"\n',
  "README.md": "## Manual install\n\n```sh\ncurl -fsSL https://sosie.page/install | sh\n```\n\n```powershell\nirm https://sosie.page/install.ps1 | iex\n```\n",
  "docs/install.md": "[release](https://github.com/o/r/releases/latest)\n",
};

test("installation follows the latest release and ignores hidden examples", () => {
  const guide = installation["docs/install.md"] + '<!-- --version 1.2.3 -->\n```sh\ncargo install --git https://sosie.page/git --tag "$tag" --locked\n```\n';
  assert.deepEqual(install(repo({ ...installation, "docs/install.md": guide })), []);
  for (const hidden of ["<!--" + guide, guide.replace("github.com", "github-com")]) {
    assert.deepEqual(install(repo({ ...installation, "docs/install.md": hidden })), ["docs/install.md: lacks a link to https://github.com/o/r/releases/latest"]);
  }
});

test("reports fixed versions even alongside the latest commands", () => {
  for (const doc of ["README.md", "docs/install.md"]) {
    for (const pin of ["--version 1.2.3", "--version=v1.2.3", "SOSIE_VERSION=1.2.3", "--tag v1.2.3", "sosie-1.2.3-darwin-arm64.tar.gz", "/releases/tag/v1.2.3"]) {
      const root = repo({ ...installation, [doc]: installation[doc] + "\n`" + pin + "`\n" });
      assert.deepEqual(install(root), [`${doc}: use the latest release instead of a fixed version`], pin);
    }
  }
});

test("a source build without a tag would install the development branch", () => {
  const line = "cargo install --git https://sosie.page/git --locked";
  const guide = installation["docs/install.md"] + "```sh\n" + line + "\n```\n";
  assert.deepEqual(install(repo({ ...installation, "docs/install.md": guide })), [`docs/install.md: build the latest stable tag instead of "${line}"`]);
});

test("installLines returns the command blocks of the Manual install section in order", () => {
  const root = repo({
    "README.md": [
      "# Tool",
      "```sh\nbefore --install\n```",
      "## Manual install",
      "Download:",
      "```sh\ncurl -fsSLO https://example.com/a.tar.gz\n\ntar -xzf a.tar.gz\n```",
      "<!--\n```sh\nhidden --line\n```\n-->",
      "### From source",
      "~~~sh\ncargo install tool \\\n  --locked\n## not a heading\n~~~",
      "## Usage",
      "```sh\ntool run\n```",
    ].join("\n\n"),
  });
  assert.deepEqual(installLines(root), [
    ["curl -fsSLO https://example.com/a.tar.gz", "tar -xzf a.tar.gz"],
    ["cargo install tool \\", "  --locked", "## not a heading"],
  ]);
});

test("installLines returns nothing without a Manual install section", () => {
  assert.deepEqual(installLines(repo({ "README.md": "# Tool\n\n## Installing\n\n```sh\ntool\n```\n" })), []);
  assert.deepEqual(installLines(repo({ "README.md": "# Tool\n\n```md\n## Manual install\n```\n\n```sh\ntool\n```\n" })), []);
});
