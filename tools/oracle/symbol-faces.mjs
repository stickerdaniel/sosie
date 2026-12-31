import { writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const STACKS = {
  sans: `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`,
  mono: `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`,
};
const STYLES = ["400", "600", "700", "italic 400", "italic 700"];
const SYMBOLS =
  "←↑→↓↔↕⇔∂∆∏∑−∕√∞∟∩∫≈≠≡≢≤≥─│┌┐└┘├┤┬┴┼═║╒╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡╢╣╤╥╦╧╨╩╪╫╬▀▄█▌▐░▒▓■□▪▫▲▼◊○●◐◑◒◓◦♀♂♠♣♥♦♩♪♫♬♯";
const MIXED = ["a→b", "漢→字", "（→）", "x ≥ y ≠ z", "├── src", "● ○ ■", "♥\u{fe0f}", "♥\u{fe0e}", "↔\u{fe0f}", "−→−", "বাংলা → x", "مرحبا → x"];
const COMMON =
  "✓★☆⇒⇐⇧⇨⇩∀∃∅∇∈∉∓∝∠∥∧∨∪∬∴∵≃≅≦≧≪≫⊂⊃⊆⊇⊕⊗⊥⋯⌘⎿⏎␣①②③④⑤⑥⑦⑧⑨⑩△▷▽◁◆◇◎◯❶❷❸❹❺❖✚⦿━┃┏┓┗┛┣┫┳┻╋╭╮╯╰╌╎▁▂▃▅▆▇▉▊▋▍▎▏";
const RARE =
  "ⅠⅡⅢⅣⅤⅥⅦⅧⅨⅩⅪⅫⅰⅱⅲⅳⅴⅵⅶⅷⅸⅹⅺⅻ↸↹⇄⇅⇆⇋⇌⇦⇵∊∋∣∦∭∮∶∷∽≌≮≯≲≳≶≷⊄⊅⊊⊋⊖⊘⊙⊠⊿⋚⋛⌅⌆⌇⌒〈〉⎰⎱⎾⏀⏁⏂⏃⏄⏅⏆⏇⏈⏉⏊⏋⏌⏚⏛⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳⑴⑵⑶⑷⑸⑹⑺⑻⑼⑽⑾⑿⒀⒁⒂⒃⒄⒅⒆⒇⒈⒉⒊⒋⒌⒍⒎⒏⒐⒑⒒⒓⒔⒕⒖⒗⒘⒙⒚⒛⒜⒝⒞⒟⒠⒡⒢⒣⒤⒥⒦⒧⒨⒩⒪⒫⒬⒭⒮⒯⒰⒱⒲⒳⒴⒵ⒶⒷⒸⒹⒺⒻⒼⒽⒾⒿⓀⓁⓃⓄⓅⓆⓇⓈⓉⓊⓋⓌⓍⓎⓏⓐⓑⓒⓓⓔⓕⓖⓗⓘⓙⓚⓛⓜⓝⓞⓟⓠⓡⓢⓣⓤⓥⓦⓧⓨⓩ⓪⓫⓬⓭⓮⓯⓰⓱⓲⓳⓴⓵⓶⓷⓸⓹⓺⓻⓼⓽⓾⓿┄┅┆┇┈┉┊┋┍┎┑┒┕┖┙┚┝┞┟┠┡┢┥┦┧┨┩┪┭┮┯┰┱┲┵┶┷┸┹┺┽┾┿╀╁╂╃╄╅╆╇╈╉╊╍╏╱╲╳╴╵╶╷╸╹╺╻╼╽╾╿▔▕▖▗▘▙▚▛▜▝▞▟▢▣▤▥▦▧▨▩▱◉◢◣◤◥☉☏☖☗☜☞☟♁♡♢♤♧♭♮♲♳♴♵♶♷♸♹♺♼♽✽✿❀❻❼❽❾❿➀➁➂➃➄➅➆➇➈➉➊➋➌➍➎➏➐➑➒➓⧺⧻⬚⮕";
const SYMBOLS2 =
  "⌖⌤⌥⌦⌧⌫⍻⍽⍾⍿⎔⏴⏵⏶⏷⏻⏼⏽⏾⏿▭▮▯▰▴▵▸▹▻▾▿◂◃◅◈◍◚◛◜◝◞◟◠◡◧◨◩◪◫◬◭◮◰◱◲◳◴◵◶◷◸◹◺◿✀✁✃✄✆✇✎✐✑✕✗✘✙✛✜✢✣✤✥✦✧✩✪✫✬✭✮✯✰✱✲✵✶✷✸✹✺✻✼✾❁❂❃❅❆❈❉❊❋❍❏❐❑❒❘❙❚❛❜❝❞❟❠❡❢❥❦❧❨❩❪❫❬❭❮❯❰❱❲❳❴❵➔➘➙➚➛➜➝➞➟➠➢➣➤➥➦➧➨➩➪➫➬➭➮➯➱➲➳➴➵➶➷➸➹➺➻➼➽➾";
const BOXES = "⇤⇥⊞⊟⊡⋮⋰⋱⟨⟩⟵⟶⟷⟸⟹⟺⨉⨯𝕏";
const MARKS = ["\u{102e0}", "a\u{102e0}", "\u{102e0}漢", "\u{102e0}عربي"];
const TEXTS = [...SYMBOLS, ...MIXED, ..."►◄∙⌂▬↨☺☻☼‽₿漢あ한אبঅก⬡✔😀", ...(COMMON + RARE).match(/.{1,24}/gu), ...SYMBOLS2.match(/.{1,24}/gu), ...MARKS, ...BOXES];

const [output] = process.argv.slice(2);
if (!output) {
  console.error("usage: symbol-faces.mjs <out.json>");
  process.exit(2);
}
const cells = Object.keys(STACKS).flatMap((stack) => STYLES.flatMap((style) => TEXTS.map((text) => ({ text, stack, style }))));
const browser = await launch();
const { page } = await newPage(browser, { width: 400, height: 400 });
await page.setContent(`<!doctype html><html lang="en"><meta charset="utf-8"><body></body></html>`);
const widths = await page.evaluate(
  ([cells, stacks]) =>
    cells
      .map(({ text, stack, style }) => {
        const span = document.createElement("span");
        span.style.cssText = `font:${style} 14px ${stacks[stack]}`;
        span.textContent = text;
        document.body.append(span, document.createElement("br"));
        return span;
      })
      .map((span) => span.getBoundingClientRect().width),
  [cells, STACKS],
);
const cdp = await page.context().newCDPSession(page);
await cdp.send("DOM.enable");
await cdp.send("CSS.enable");
const { root } = await cdp.send("DOM.getDocument");
const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector: "span" });
const rows = [];
for (const [i, nodeId] of nodeIds.entries()) {
  const { fonts } = await cdp.send("CSS.getPlatformFontsForNode", { nodeId });
  rows.push({ ...cells[i], faces: fonts.map((f) => f.postScriptName).sort(), width: widths[i] });
}
const chromium = browser.version();
await browser.close();
const list = (name, rows) => `  "${name}": [\n${rows.map((r) => `    ${JSON.stringify(r)}`).join(",\n")}\n  ]`;
const box = (r) => BOXES.includes(r.text);
writeFileSync(output, `{\n  "chromium": ${JSON.stringify(chromium)},\n${list("rows", rows.filter((r) => !box(r)))},\n${list("boxes", rows.filter(box))}\n}\n`);
console.log(`${rows.length} rows`);
