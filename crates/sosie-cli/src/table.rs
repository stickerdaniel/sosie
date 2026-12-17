macro_rules! png_receivers {
    () => {
        "These receivers need --format png: Slack image blocks, Outlook for Windows,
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

pub const EXIT: &str = "Exit status: 0 on success, also with warnings that lose nothing; 3 when
render wrote both images but simplified content, as each loss warning on
stderr names; 2 when the input is wrong (usage, JSON, an unknown field, kind
or warning code, a limit, a refusal); 1 for file, encoder, network and
GitHub errors.";

pub const COMMANDS: [Command; 5] = [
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
            png_receivers!()
        ),
    },
    Command {
        name: "render",
        positionals: &["<resolved.json>", "<out-prefix>"],
        options: &[PAGE_WIDTH, DPR, FONT_SCALE, FORMAT, FAST, ALLOW_FALLBACK],
        summary: "Render a resolved GitHub surface in light and dark",
        details: concat!(
            "Draws the surface of resolved.json (kind markdown, comment, review-comment\nor review) without a network connection, writes <out-prefix>-light.<ext> and\n<out-prefix>-dark.<ext> and prints both paths. resolved.json of - reads stdin.\n\nstderr names each warning of both themes and of the resolve step once, as\n<code>: <element> (<impact>, <origin>). A loss warning means the images\nsimplify GitHub's content: render then exits 3 unless --allow-fallback.\n\n",
            png_receivers!()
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
        options: &[],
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
pull request's head. A link makes at most 4 calls, 20 for a review comment
and 30 for a review. Replies and other URLs are refused."#,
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
