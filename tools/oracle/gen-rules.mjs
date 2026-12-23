import { readFileSync, writeFileSync } from "node:fs";

const RULES = "crates/sosie-core/rules/github-web.json";
const TOKENS = "assets/primer-tokens.json";
const OUT = "crates/sosie-core/src/github/rules.rs";

const captured = JSON.parse(readFileSync(RULES, "utf8")).rules;
const tokens = JSON.parse(readFileSync(TOKENS, "utf8")).themes;
const px = (v) => {
  const n = Number.parseFloat(v);
  if (!Number.isFinite(n)) throw new Error(`not a length: ${v}`);
  return n;
};
const num = (v) => {
  const s = String(Number(v.toFixed(6)));
  return s.includes(".") || s.includes("e") ? s : `${s}.0`;
};

function rule(name) {
  const seen = [];
  for (const [variant, kinds] of Object.entries(captured))
    for (const [kind, rules] of Object.entries(kinds)) if (rules[name]) seen.push({ where: `${variant}/${kind}`, r: rules[name] });
  if (!seen.length) throw new Error(`${RULES} holds no rule ${name}`);
  return seen;
}

const LAYOUT = ["fontSize", "fontWeight", "fontStyle", "lineHeight", "marginBottom", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft", "borderBottomWidth", "borderLeftWidth", "borderTopLeftRadius", "textUnderlineOffset", "verticalAlign", "whiteSpace", "tabSize", "height"];

function layout(name, skip = []) {
  const seen = rule(name);
  const first = seen[0];
  for (const s of seen)
    for (const p of LAYOUT)
      if (!skip.includes(p) && s.r[p] !== first.r[p]) throw new Error(`${name}.${p} differs: ${first.where} ${first.r[p]}, ${s.where} ${s.r[p]}`);
  return first.r;
}

function color(css) {
  const m = css.match(/^rgba?\(([^)]+)\)$/);
  if (!m) throw new Error(`not a color: ${css}`);
  const [r, g, b, a = "1"] = m[1].split(",").map((x) => x.trim());
  return [Number(r), Number(g), Number(b), Math.round(Number(a) * 255)];
}

function hex(v) {
  const s = v.replace("#", "");
  const n = (i) => Number.parseInt(s.slice(i, i + 2), 16);
  return [n(0), n(2), n(4), s.length === 8 ? n(6) : 255];
}

const rgba = ([r, g, b, a]) => `Rgba { r: ${r}, g: ${g}, b: ${b}, a: ${a} }`;

const SYNTAX = [
  ["pl-c", "comment"],
  ["pl-c1", "constant"],
  ["pl-e", "entity"],
  ["pl-en", "entity"],
  ["pl-smi", "storage-modifier-import"],
  ["pl-ent", "entity-tag"],
  ["pl-k", "keyword"],
  ["pl-s", "string"],
  ["pl-pds", "string"],
  ["pl-sr", "string"],
  ["pl-v", "variable"],
  ["pl-smw", "variable"],
  ["pl-bu", "brackethighlighter-unmatched"],
  ["pl-ii", "invalid-illegal-text", "invalid-illegal-bg"],
  ["pl-c2", "carriage-return-text", "carriage-return-bg"],
  ["pl-ml", "markup-list"],
  ["pl-mh", "markup-heading", null, 700],
  ["pl-ms", "markup-heading", null, 700],
  ["pl-mi", "markup-italic", null, null, true],
  ["pl-mb", "markup-bold", null, 700],
  ["pl-md", "markup-deleted-text", "markup-deleted-bg"],
  ["pl-mi1", "markup-inserted-text", "markup-inserted-bg"],
  ["pl-mc", "markup-changed-text", "markup-changed-bg"],
  ["pl-mi2", "markup-ignored-text", "markup-ignored-bg"],
  ["pl-mdr", "meta-diff-range", null, 700],
  ["pl-ba", "brackethighlighter-angle"],
  ["pl-sg", "sublimelinter-gutter-mark"],
  ["pl-corl", "constant-other-reference-link", null, null, null, true],
];

const body = layout("body", ["height", "verticalAlign", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft", "listStyleType"]);
const base = px(body.fontSize);
const headings = ["h1", "h2", "h3", "h4", "h5", "h6"].map((h) => layout(h, ["height"]));
const headingBottom = new Set(headings.slice(0, 5).map((h) => h.marginBottom));
if (headingBottom.size !== 1) throw new Error(`h1 to h5 margin-bottom differ: ${[...headingBottom]}`);
headings[5] = { ...headings[5], marginBottom: headings[0].marginBottom };
const headingMargin = px(rule("heading")[0].r.marginTop);
const p = layout("p", ["height", "listStyleType"]);
const ul = layout("ul", ["height", "listStyleType"]);
const liGap = layout("li + li", ["height", "listStyleType"]);
const liP = layout("li > p", ["height", "listStyleType"]);
const quote = layout("blockquote", ["height", "listStyleType"]);
const hr = layout("hr", ["listStyleType"]);
const highlight = layout("highlight", ["height", "listStyleType"]);
const pre = layout("highlight pre", ["height", "listStyleType"]);
const code = layout("code", ["listStyleType"]);
const headingCode = layout("heading code", ["listStyleType", "height"]);
const headingWithCode = layout("heading with code", ["listStyleType", "height"]);
const link = layout("a", ["listStyleType"]);
const emoji = layout("g-emoji", ["listStyleType"]);
const mention = layout("user-mention", ["listStyleType"]);
const strong = layout("strong", ["listStyleType"]);
const table = layout("table", ["height", "listStyleType"]);
const th = layout("th", ["height", "listStyleType", "verticalAlign"]);
const td = layout("td", ["height", "listStyleType", "verticalAlign"]);
for (const p of ["paddingTop", "paddingLeft", "borderLeftWidth"])
  if (th[p] !== td[p]) throw new Error(`th.${p} ${th[p]} differs from td.${p} ${td[p]}`);

const taskInput = layout("task input", ["height", "listStyleType"]);
const taskGap = layout("task + task", ["height", "listStyleType"]);
const taskContainer = layout("task container", ["height", "listStyleType"]);
const taskRow = layout("task row", ["height", "listStyleType"]);
const taskInner = layout("task row inner", ["height", "listStyleType"]);
const taskFlex = layout("task flex", ["height", "listStyleType"]);
const taskHandleBox = layout("task handle box", ["height", "listStyleType"]);
const taskHandle = layout("task handle", ["height", "listStyleType"]);
const taskItems = layout("task items", ["height", "listStyleType"]);
const taskChecked = layout("task checked", ["listStyleType"]);
const taskCheck = layout("task check::before", ["listStyleType"]);
const taskText = layout("task text", ["height", "listStyleType"]);
const taskActions = layout("task actions", ["listStyleType"]);
const taskNested = layout("task nested", ["height", "listStyleType"]);
const taskBullet = layout("task bullet", ["height", "listStyleType"]);
const exact = (name, r, prop, want) => {
  for (const s of rule(name)) if (s.r[prop] !== want) throw new Error(`${name}.${prop} is ${s.r[prop]} in ${s.where}, the renderer draws ${want}`);
  return r;
};
exact("task checked", taskChecked, "width", taskChecked.height);
exact("task input", taskInput, "verticalAlign", "middle");
exact("task input", taskInput, "marginTop", "0px");
exact("task check::before", taskCheck, "maskSize", "75%");
exact("task actions", taskActions, "height", taskActions.width);
exact("task text", taskText, "paddingBottom", taskText.paddingTop);
const percent = (v) => {
  const m = String(v).match(/^([0-9.]+)%$/);
  if (!m) throw new Error(`not a percentage: ${v}`);
  return Number(m[1]) / 100;
};

const box = (r) => `Block { size: ${num(px(r.fontSize))}, line_height: ${num(px(r.lineHeight))}, weight: ${Number(r.fontWeight)}, margin_bottom: ${num(px(r.marginBottom))}, padding_bottom_em: ${num(px(r.paddingBottom) / px(r.fontSize))}, border_bottom: ${num(px(r.borderBottomWidth))} }`;

function diffPalette(theme) {
  const t = tokens[theme];
  const d = (name) => rgba(hex(t[name]));
  return `pub(crate) const DIFF_${theme.toUpperCase()}: DiffPalette = DiffPalette {
    fg: ${d("fgColor-default")},
    muted: ${d("fgColor-muted")},
    border: ${d("borderColor-default")},
    line: ${d("borderColor-muted")},
    success: ${d("fgColor-success")},
    danger: ${d("fgColor-danger")},
    attention: ${d("fgColor-attention")},
    attention_border: ${d("borderColor-attention-emphasis")},
    success_emphasis: ${d("bgColor-success-emphasis")},
    danger_emphasis: ${d("bgColor-danger-emphasis")},
    on_emphasis: ${d("fgColor-onEmphasis")},
    badge: ${d("timelineBadge-bgColor")},
    addition_line: ${d("diffBlob-additionLine-bgColor")},
    addition_num: ${d("diffBlob-additionNum-bgColor")},
    addition_word: ${d("diffBlob-additionWord-bgColor")},
    deletion_line: ${d("diffBlob-deletionLine-bgColor")},
    deletion_num: ${d("diffBlob-deletionNum-bgColor")},
    deletion_word: ${d("diffBlob-deletionWord-bgColor")},
    hunk_line: ${d("diffBlob-hunkLine-bgColor")},
    hunk_fg: ${d("diffBlob-hunkLine-fgColor")},
    hunk_num: ${d("diffBlob-hunkNum-bgColor-rest")},
};`;
}

const ALERTS = [
  ["note", "accent", "INFO"],
  ["tip", "success", "LIGHT_BULB"],
  ["important", "done", "REPORT"],
  ["warning", "attention", "ALERT"],
  ["caution", "danger", "STOP"],
];

function palette(theme) {
  const t = tokens[theme];
  const v = `${theme}-800`;
  const issue = captured[v].issue;
  const c = (name, prop = "color") => rgba(color(issue[name][prop]));
  const syntax = SYNTAX.map(([cls, text, bg, weight, italic, underline]) => {
    const fg = hex(t[`color-prettylights-syntax-${text}`]);
    const back = bg ? `Some(${rgba(hex(t[`color-prettylights-syntax-${bg}`]))})` : "None";
    return `        Syntax { class: "${cls}", color: ${rgba(fg)}, background: ${back}, weight: ${weight ?? 400}, italic: ${italic ?? false}, underline: ${underline ?? false} },`;
  });
  const alerts = ALERTS.map(([kind, token, icon]) => `        Alert { class: "markdown-alert-${kind}", icon: octicon::${icon}, border: ${rgba(hex(t[`borderColor-${token}-emphasis`]))}, title: ${rgba(hex(t[`fgColor-${token}`]))} },`).join("\n");
  return `pub(crate) const ${theme.toUpperCase()}: Palette = Palette {
    background: ${rgba(hex(t["bgColor-default"]))},
    fg: ${c("body")},
    muted: ${c("blockquote")},
    accent: ${c("a")},
    heading_border: ${c("h1", "borderBottomColor")},
    quote_border: ${c("blockquote", "borderLeftColor")},
    hr: ${c("hr", "backgroundColor")},
    code_background: ${c("code", "backgroundColor")},
    bg_muted: ${c("highlight pre", "backgroundColor")},
    h6: ${c("h6")},
    table_border: ${c("td", "borderLeftColor")},
    table_stripe: ${c("tr even", "backgroundColor")},
    task_checked: ${c("task checked", "backgroundColor")},
    task_check: ${c("task check::before", "backgroundColor")},
    task_unchecked: ${c("task unchecked", "backgroundColor")},
    task_unchecked_border: ${c("task unchecked", "borderTopColor")},
    button: ${rgba(hex(t["button-default-bgColor-rest"]))},
    button_border: ${rgba(hex(t["button-default-borderColor-rest"]))},
    syntax: &[
${syntax.join("\n")}
    ],
    alerts: [
${alerts}
    ],
};`;
}

function checkSyntax() {
  const problems = [];
  for (const [variant, kinds] of Object.entries(captured))
    for (const rules of Object.values(kinds))
      for (const [cls, r] of Object.entries(rules)) {
        if (!cls.startsWith("pl-")) continue;
        const entry = SYNTAX.find(([c]) => c === cls);
        const theme = variant.split("-")[0];
        const want = entry ? hex(tokens[theme][`color-prettylights-syntax-${entry[1]}`]) : color(rules["highlight pre"]?.color ?? r.color);
        if (JSON.stringify(color(r.color)) !== JSON.stringify(want)) problems.push(`${variant} ${cls}: captured ${r.color}, table ${want}`);
        if ((r.textDecorationLine === "underline") !== Boolean(entry?.[5])) problems.push(`${variant} ${cls}: captured ${r.textDecorationLine}, table underline ${Boolean(entry?.[5])}`);
      }
  if (problems.length) throw new Error(`syntax looks differ from the capture:\n${problems.join("\n")}`);
}

checkSyntax();
const out = `// Generated by tools/oracle/gen-rules.mjs from crates/sosie-core/rules/github-web.json and assets/primer-tokens.json. Do not edit.

use super::octicon;
use crate::color::Rgba;

pub(crate) struct Block {
    pub size: f32,
    pub line_height: f32,
    pub weight: u16,
    pub margin_bottom: f32,
    pub padding_bottom_em: f64,
    pub border_bottom: f32,
}

pub(crate) struct Syntax {
    pub class: &'static str,
    pub color: Rgba,
    pub background: Option<Rgba>,
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
}

pub(crate) struct Alert {
    pub class: &'static str,
    pub icon: &'static str,
    pub border: Rgba,
    pub title: Rgba,
}

pub(crate) struct Palette {
    pub background: Rgba,
    pub fg: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub heading_border: Rgba,
    pub quote_border: Rgba,
    pub hr: Rgba,
    pub code_background: Rgba,
    pub bg_muted: Rgba,
    pub h6: Rgba,
    pub table_border: Rgba,
    pub table_stripe: Rgba,
    pub task_checked: Rgba,
    pub task_check: Rgba,
    pub task_unchecked: Rgba,
    pub task_unchecked_border: Rgba,
    pub button: Rgba,
    pub button_border: Rgba,
    pub syntax: &'static [Syntax],
    pub alerts: [Alert; ${ALERTS.length}],
}

pub(crate) struct DiffPalette {
    pub fg: Rgba,
    pub muted: Rgba,
    pub border: Rgba,
    pub line: Rgba,
    pub success: Rgba,
    pub danger: Rgba,
    pub attention: Rgba,
    pub attention_border: Rgba,
    pub success_emphasis: Rgba,
    pub danger_emphasis: Rgba,
    pub on_emphasis: Rgba,
    pub badge: Rgba,
    pub addition_line: Rgba,
    pub addition_num: Rgba,
    pub addition_word: Rgba,
    pub deletion_line: Rgba,
    pub deletion_num: Rgba,
    pub deletion_word: Rgba,
    pub hunk_line: Rgba,
    pub hunk_fg: Rgba,
    pub hunk_num: Rgba,
}

pub(crate) const SANS: &str = ${JSON.stringify(body.fontFamily)};
pub(crate) const MONO: &str = ${JSON.stringify(pre.fontFamily)};
pub(crate) const BASE_SIZE: f32 = ${num(base)};
pub(crate) const BASE_LINE_HEIGHT: f32 = ${num(px(body.lineHeight) / base)};
pub(crate) const PARAGRAPH_MARGIN: f32 = ${num(px(p.marginBottom))};
pub(crate) const HEADING_MARGIN_TOP: f32 = ${num(headingMargin)};
pub(crate) const HEADINGS: [Block; 6] = [
${headings.map((h) => `    ${box(h)},`).join("\n")}
];
pub(crate) const LIST_INDENT: f32 = ${num(px(ul.paddingLeft))};
pub(crate) const LIST_MARGIN: f32 = ${num(px(ul.marginBottom))};
pub(crate) const LIST_ITEM_GAP: f32 = ${num(px(liGap.marginTop) / base)};
pub(crate) const LIST_PARAGRAPH_MARGIN_TOP: f32 = ${num(px(liP.marginTop))};
pub(crate) const QUOTE_PADDING_X: f32 = ${num(px(quote.paddingLeft))};
pub(crate) const QUOTE_BORDER: f32 = ${num(px(quote.borderLeftWidth))};
pub(crate) const QUOTE_MARGIN: f32 = ${num(px(quote.marginBottom))};
pub(crate) const HR_HEIGHT: f32 = ${num(px(hr.height))};
pub(crate) const HR_MARGIN: f32 = ${num(px(hr.marginBottom))};
pub(crate) const HIGHLIGHT_MARGIN: f32 = ${num(px(highlight.marginBottom))};
pub(crate) const PRE_SIZE: f32 = ${num(px(pre.fontSize) / base)};
pub(crate) const PRE_LINE_HEIGHT: f32 = ${num(px(pre.lineHeight) / px(pre.fontSize))};
pub(crate) const PRE_PADDING: f32 = ${num(px(pre.paddingTop))};
pub(crate) const PRE_RADIUS: f32 = ${num(px(pre.borderTopLeftRadius))};
pub(crate) const PRE_MIN_HEIGHT: f32 = ${num(px(pre.minHeight))};
pub(crate) const PRE_TAB: u32 = ${Number(pre.tabSize)};
pub(crate) const CODE_SIZE: f32 = ${num(px(code.fontSize) / base)};
pub(crate) const CODE_PADDING_Y: f32 = ${num(px(code.paddingTop) / px(code.fontSize))};
pub(crate) const CODE_PADDING_X: f32 = ${num(px(code.paddingLeft) / px(code.fontSize))};
pub(crate) const CODE_RADIUS: f32 = ${num(px(code.borderTopLeftRadius))};
pub(crate) const CODE_TAB: u32 = ${Number(code.tabSize)};
pub(crate) const HEADING_CODE_SIZE: f32 = ${num(px(headingCode.fontSize) / px(headingWithCode.fontSize))};
pub(crate) const HEADING_CODE_PADDING_Y: f32 = ${num(px(headingCode.paddingTop) / px(headingCode.fontSize))};
pub(crate) const HEADING_CODE_PADDING_X: f32 = ${num(px(headingCode.paddingLeft) / px(headingCode.fontSize))};
pub(crate) const STRONG_WEIGHT: u16 = ${Number(strong.fontWeight)};
pub(crate) const MENTION_WEIGHT: u16 = ${Number(mention.fontWeight)};
pub(crate) const UNDERLINE_OFFSET: f32 = ${num(px(link.textUnderlineOffset))};
pub(crate) const EMOJI_SIZE: f32 = ${num(px(emoji.fontSize) / base)};
pub(crate) const EMOJI_VERTICAL_ALIGN: f32 = ${num(px(emoji.verticalAlign) / px(emoji.fontSize))};
pub(crate) const TABLE_MARGIN: f32 = ${num(px(table.marginBottom))};
pub(crate) const TABLE_CELL_PADDING_Y: f32 = ${num(px(td.paddingTop))};
pub(crate) const TABLE_CELL_PADDING_X: f32 = ${num(px(td.paddingLeft))};
pub(crate) const TABLE_BORDER: f32 = ${num(px(td.borderLeftWidth))};
pub(crate) const TABLE_HEADER_WEIGHT: u16 = ${Number(th.fontWeight)};
pub(crate) const EMOJI_FAMILY: &str = ${JSON.stringify(emoji.fontFamily)};
pub(crate) const TASK_NATIVE_CHECKBOX: f32 = ${num(px(taskInput.width))};
pub(crate) const TASK_NATIVE_MARGIN_LEFT: f32 = ${num(px(taskInput.marginLeft) / px(taskInput.fontSize))};
pub(crate) const TASK_NATIVE_MARGIN_RIGHT: f32 = ${num(px(taskInput.marginRight) / px(taskInput.fontSize))};
pub(crate) const TASK_NATIVE_MARGIN_BOTTOM: f32 = ${num(px(taskInput.marginBottom) / px(taskInput.fontSize))};
pub(crate) const TASK_NATIVE_GAP: f32 = ${num(px(taskGap.marginTop))};
pub(crate) const TASK_CONTAINER_TOP: f32 = ${num(px(taskContainer.marginTop))};
pub(crate) const TASK_ROW_GAP: f32 = ${num(px(taskRow.marginTop))};
pub(crate) const TASK_ROW_SHIFT: f32 = ${num(px(taskRow.marginLeft))};
pub(crate) const TASK_ROW_OVERHANG: f32 = ${num(-px(taskInner.marginRight))};
pub(crate) const TASK_ACTIONS_GAP: f32 = ${num(px(taskFlex.columnGap))};
pub(crate) const TASK_HANDLE: f32 = ${num(px(taskHandle.width))};
pub(crate) const TASK_HANDLE_GAP: f32 = ${num(px(taskHandleBox.columnGap))};
pub(crate) const TASK_CHECKBOX: f32 = ${num(px(taskChecked.width))};
pub(crate) const TASK_CHECKBOX_TOP: f32 = ${num(px(taskChecked.marginTop))};
pub(crate) const TASK_CHECKBOX_RADIUS: f32 = ${num(px(taskChecked.borderTopLeftRadius))};
pub(crate) const TASK_CHECKBOX_BORDER: f32 = ${num(px(taskChecked.borderTopWidth))};
pub(crate) const TASK_CHECK_HEIGHT: f32 = ${num(px(taskCheck.height))};
pub(crate) const TASK_CHECK_MASK: f32 = ${num(percent(taskCheck.maskSize))};
pub(crate) const TASK_TEXT_GAP: f32 = ${num(px(taskItems.columnGap))};
pub(crate) const TASK_TEXT_PADDING: f32 = ${num(px(taskText.paddingTop))};
pub(crate) const TASK_TEXT_LINE_HEIGHT: f32 = ${num(px(taskText.lineHeight))};
pub(crate) const TASK_ACTIONS: f32 = ${num(px(taskActions.width))};
pub(crate) const TASK_NESTED_INDENT: f32 = ${num(px(taskNested.marginLeft))};
pub(crate) const TASK_BULLET_END: f32 = ${num(px(taskBullet.marginRight))};

${palette("light")}

${palette("dark")}

${diffPalette("light")}

${diffPalette("dark")}
`;

if (process.argv.includes("--check")) {
  if (readFileSync(OUT, "utf8") !== out) {
    console.error(`${OUT} differs from the output of tools/oracle/gen-rules.mjs`);
    process.exit(1);
  }
  console.log(`${OUT} is current`);
} else {
  writeFileSync(OUT, out);
  console.log(`wrote ${OUT}`);
}
