macro_rules! formats {
    () => {
        "WebP allows at most 16383 px per side. When one image is taller and --format
is not given, both images are PNG, stderr warns too-tall-for-webp, and old
.webp files at the same prefix are removed. With --format webp it is an error.

These receivers need --format png: Slack image blocks, Outlook for Windows,
LinkedIn and Facebook og:image, Gmail (converts WebP to JPG), desk albums
with labels."
    };
}

#[derive(Debug)]
pub struct Opt {
    pub name: &'static str,
    pub value: &'static str,
    pub default: &'static str,
    pub help: &'static str,
}

#[derive(Debug)]
pub struct Command {
    pub name: &'static str,
    pub positionals: &'static [&'static str],
    pub options: &'static [Opt],
    pub summary: &'static str,
    pub details: &'static str,
}

const FORMAT: Opt = Opt {
    name: "--format",
    value: "webp|png",
    default: "webp",
    help: "lossless WebP, or PNG for receivers without WebP",
};
const FAST: Opt = Opt {
    name: "--fast",
    value: "",
    default: "off",
    help: "PNG in about a quarter of the time, files about 1.8 times larger; needs --format png",
};
const DPR: Opt = Opt {
    name: "--dpr",
    value: "<1 to 4>",
    default: "2",
    help: "device pixels per CSS px",
};
const FONT_SCALE: Opt = Opt {
    name: "--font-scale",
    value: "<0.5 to 2>",
    default: "1",
    help: "factor on the body font sizes",
};
const ALLOW_FALLBACK: Opt = Opt {
    name: "--allow-fallback",
    value: "",
    default: "off",
    help: "exit 0 also when a loss warning simplified the images",
};
const PAGE_WIDTH: Opt = Opt {
    name: "--width",
    value: "<css px>",
    default: "800",
    help: "page width for a comment, body width for markdown",
};

const REF: Opt = Opt {
    name: "--ref",
    value: "<ref>",
    default: "the first part after /blob/",
    help: "the branch or tag in a file link, for one with a slash",
};

pub const EXIT: &str = "Exit status: 0 on success, also with warnings that lose nothing; 3 when
render or preview wrote both images but simplified content, as each loss
warning on stderr names; 2 when the input is wrong (usage, JSON, an unknown
field, kind or warning code, a limit, a refusal); 1 for file, encoder,
network and GitHub errors.";

pub const COMMANDS: [Command; 6] = [
    Command {
        name: "chart",
        positionals: &["<metrics.json>", "<out-prefix>"],
        options: &[
            Opt {
                name: "--width",
                value: "<css px>",
                default: "978",
                help: "CSS px from 646 to 4096",
            },
            FORMAT,
        ],
        summary: "Render metric bars in light and dark",
        details: concat!(
            r#"Renders metric bars in light and dark at dpr 2, writes
<out-prefix>-light.<ext> and <out-prefix>-dark.<ext> and prints both paths.
metrics.json of - reads stdin.

metrics.json: { "title"?: string, "metrics": [{ "name": string, "unit": string, "before": number, "after": number, "lowerIsBetter": boolean }] }

A name wider than the 250 px name column wraps at its spaces and makes its
row taller. Each such name prints a warning to stderr; the files are still
written. A single word wider than 250 px is a metrics.json error.

"#,
            formats!()
        ),
    },
    Command {
        name: "render",
        positionals: &["<resolved.json>", "<out-prefix>"],
        options: &[PAGE_WIDTH, DPR, FONT_SCALE, FORMAT, FAST, ALLOW_FALLBACK],
        summary: "Render a resolved GitHub surface in light and dark",
        details: concat!(
            "Draws the surface of resolved.json (kind markdown, comment, review-comment\nor review) without a network connection, writes <out-prefix>-light.<ext> and\n<out-prefix>-dark.<ext> and prints both paths. resolved.json of - reads stdin.\n\nstderr names each warning of both themes and of the resolve step once, as\n<code>: <element> (<impact>, <origin>). A loss warning means the images\nsimplify GitHub's content: render then exits 3 unless --allow-fallback.\n\n",
            formats!()
        ),
    },
    Command {
        name: "explain",
        positionals: &["<resolved.json>"],
        options: &[PAGE_WIDTH, DPR, FONT_SCALE],
        summary: "Print the layout report of a resolved surface as JSON",
        details: "Lays out resolved.json in light and dark and prints the size per theme,\nthe warnings of both themes and of the resolve step as { code, element,\nimpact, origin }, the count of clipped lines and the resolve cost as JSON.\nDraws, encodes and fetches nothing. resolved.json of - reads stdin.",
    },
    Command {
        name: "resolve",
        positionals: &["<spec.json>", "<resolved.json>"],
        options: &[REF],
        summary: "Resolve a spec through GitHub's API into resolved JSON",
        details: r#"Renders the body of spec.json with POST /markdown in the context of its
repository and writes resolved.json. It creates nothing on GitHub. A
spec.json of - reads stdin, and a resolved.json of - prints the JSON to
stdout instead of the path.

spec.json: { "repo": "owner/name", "issue"?: number, "body": string,
  "preview"?: { "login"?, "author_association"?, "created_at"?, "now"? } }
With "issue" the result is a comment on that issue or pull request,
without it a bare markdown body. The token comes from GH_TOKEN, then
GITHUB_TOKEN, and goes to api.github.com only; public repositories
resolve without one when preview.login names the author.

In place of spec.json, a GitHub link resolves the posted HTML of what it
names: an issue or pull request comment
(https://github.com/owner/name/issues/1#issuecomment-2) becomes a comment,
an issue or pull request link (https://github.com/owner/name/pull/3) its
description as a markdown body. A review comment
(https://github.com/owner/name/pull/3#discussion_r4) and a review
(https://github.com/owner/name/pull/3#pullrequestreview-5) resolve at the
pull request's head. A link makes at most 5 calls, 20 for a review comment
and 30 for a review. A link to a Markdown file
(https://github.com/owner/name/blob/main/README.md) resolves the file as its
page shows it, with 2 calls and 1 more for each image from the repository.
Replies and other URLs are refused."#,
    },
    Command {
        name: "preview",
        positionals: &["<input>"],
        options: &[
            Opt {
                name: "--repo",
                value: "<owner/name>",
                default: "none",
                help: "read <input> as the Markdown body of a draft in this repository",
            },
            Opt {
                name: "--file",
                value: "<path>",
                default: "off",
                help: "read <input> as the Markdown file at this path of --repo",
            },
            Opt {
                name: "--issue",
                value: "<number>",
                default: "the body of a new issue or pull request",
                help: "draw a comment on this issue or pull request",
            },
            Opt {
                name: "--login",
                value: "<login>",
                default: "the GH_TOKEN account",
                help: "the comment's author",
            },
            Opt {
                name: "--author-association",
                value: "<role>",
                default: "unknown, a loss warning",
                help: "OWNER, MEMBER, COLLABORATOR, CONTRIBUTOR or NONE for the role badge",
            },
            Opt {
                name: "--out",
                value: "<prefix>",
                default: "a new sosie-preview-N directory in the temp directory",
                help: "write <prefix>-light.<ext> and <prefix>-dark.<ext>",
            },
            Opt {
                name: "--ref",
                value: "<ref>",
                default: "the first part after /blob/, with --file the default branch",
                help: "the branch or tag of the file",
            },
            Opt {
                name: "--local-image",
                value: "<path>",
                default: "none",
                help: "with --file, one more image from the disk; repeat it for more",
            },
            Opt {
                name: "--width",
                value: "<css px>",
                default: "800",
                help: "page width for a comment, body width for markdown, 838 for a file",
            },
            DPR,
            FONT_SCALE,
            FORMAT,
            FAST,
            ALLOW_FALLBACK,
        ],
        summary: "Resolve and render a draft in light and dark in one step",
        details: concat!(
            r#"Resolves <input> as resolve does and draws it as render does, without a
resolved.json in between. It creates nothing on GitHub.

With --repo, <input> is the Markdown body of a draft, and preview sends it
to GitHub's Markdown API (POST /markdown) in the context of that
repository. Only with --repo do --issue, --login and --author-association
apply. Without --repo, <input> is anything resolve reads: a spec.json of a
comment, review or review comment, or a GitHub link. An <input> of - reads
Markdown from stdin with --repo and JSON without.

With --repo and --file, <input> is a Markdown file that is not pushed yet,
and preview draws it as github.com draws the file at that path.
A relative image comes from the disk when Git tracks it in the work tree
of <input> and a remote of that tree is --repo, so `git add` is enough for a
new image. Any other image on the disk needs --local-image with its path.
stderr names each image from the disk. All other relative images come from
the repository at --ref. With --ref or with stdin, only --local-image reads
an image from the disk. A file has no author: --issue, --login and
--author-association do not apply. GitHub's Markdown API reads at most
399,999 bytes. stderr names what the drawing lacks: Mermaid, GeoJSON,
TopoJSON, STL, math, front matter, footnotes and videos.

A Markdown file, with --file or as a link, is 838 px wide without --width,
like a README on the page of its repository in a window of 1280 px.

Without --out, preview creates a new directory sosie-preview-N in the
system temp directory (TMPDIR on Unix, TMP or TEMP on Windows) and writes
draft-light.<ext> and draft-dark.<ext> there, so each run gets new files.
A run that fails before writing leaves no directory. stdout holds the
absolute light path, then the absolute dark path.

A comment or review without an author association has no role badge:
stderr warns author-association-unknown, and preview exits 3 unless the
run has --allow-fallback. The Author badge marks the opener of the issue or
pull request. A new issue or pull request body has no author and no badge.
stderr names each warning once, as render does.

Examples:
  A comment on issue 12:
    sosie preview body.md --repo owner/name --issue 12 --login octocat --author-association MEMBER
  A new issue or pull request body, an image without the title:
    sosie preview body.md --repo owner/name
  A README on your disk, as its page will show it:
    sosie preview README.md --repo owner/name --file README.md
  A review or review comment spec:
    sosie preview spec.json
  A posted comment:
    sosie preview https://github.com/owner/name/pull/3#issuecomment-2
  A Markdown file of the branch feature/docs:
    sosie preview https://github.com/owner/name/blob/feature/docs/README.md --ref feature/docs

"#,
            formats!()
        ),
    },
    Command {
        name: "update",
        positionals: &[],
        options: &[],
        summary: "Verify or update the standalone CLI to the latest stable release",
        details: "Checks the running executable and its cached archive against GitHub Releases.\nUpdates only the standard installer directory or the reserved latest directory.\nPrints the verified version and absolute path. Other locations need the\ninstaller or their package manager. On Windows the replaced executable stays\nas .sosie.old.exe until the next update or installer run removes it.",
    },
];

pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

pub fn global_usage() -> String {
    let mut out = String::from("Usage: sosie <command> [options]\n\nCommands:\n");
    for c in &COMMANDS {
        out.push_str(&format!("  {:<9} {}\n", c.name, c.summary));
    }
    out.push_str("\nRun sosie <command> --help for its arguments, options and exit statuses.\nsosie --version prints the version.");
    out
}

pub fn usage(c: &Command) -> String {
    let mut out = format!("Usage: sosie {}", c.name);
    for positional in c.positionals {
        out.push(' ');
        out.push_str(positional);
    }
    if !c.options.is_empty() {
        out.push_str(" [options]");
    }
    out.push_str("\n\n");
    out.push_str(c.details);
    out.push('\n');
    if !c.options.is_empty() {
        out.push_str("\nOptions:\n");
        for o in c.options {
            let flag = format!("{} {}", o.name, o.value);
            let flag = flag.trim_end();
            out.push_str(&format!("  {flag:<24} {}, default {}\n", o.help, o.default));
        }
    }
    out.push('\n');
    out.push_str(EXIT);
    out
}
