export const PROPS = [
  "fontFamily", "fontSize", "fontWeight", "fontStyle", "lineHeight", "color", "backgroundColor",
  "marginTop", "marginBottom", "marginLeft", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft",
  "borderTopWidth", "borderBottomWidth", "borderLeftWidth", "borderTopColor", "borderBottomColor", "borderLeftColor", "borderTopLeftRadius",
  "textDecorationLine", "textDecorationColor", "textDecorationThickness", "textUnderlineOffset",
  "listStyleType", "listStylePosition", "whiteSpace", "tabSize", "overflowWrap", "wordBreak", "verticalAlign", "height", "minHeight", "boxSizing",
  "marginRight", "width", "columnGap", "gridTemplateRows", "maskSize",
];

const PL = ["pl-c", "pl-c1", "pl-e", "pl-en", "pl-ent", "pl-k", "pl-kos", "pl-s", "pl-pds", "pl-smi", "pl-s1", "pl-v", "pl-sr", "pl-cce", "pl-mi", "pl-mb", "pl-md", "pl-mi1", "pl-mdr", "pl-mh", "pl-ms", "pl-ba", "pl-sg", "pl-corl", "pl-bu", "pl-ii", "pl-c2", "pl-sre", "pl-smw", "pl-mc", "pl-mi2", "pl-token", "pl-pse", "pl-v"];

export const RULES = {
  body: "",
  p: ":scope > p:not(:last-child)",
  h1: ":scope > h1:not(:last-child)", h2: ":scope > h2:not(:last-child)", h3: ":scope > h3:not(:last-child)", h4: ":scope > h4:not(:last-child)", h5: ":scope > h5:not(:last-child)", h6: ":scope > h6",
  heading: ":scope > :is(h1, h2, h3, h4, h5, h6):not(:first-child)",
  ul: ":scope > ul:not(:last-child)", ol: ":scope > ol:not(:last-child)", "ul ul": "ul ul", "ol ol": "ol ol", "ul ul ul": "ul ul ul", "ol ul": "ol ul",
  li: "li", "li + li": "li + li", "li > p": "li > p", "li > p + p": "li > p + p",
  blockquote: ":scope > blockquote:not(:last-child)", "blockquote blockquote": "blockquote blockquote",
  hr: "hr",
  highlight: ":scope > div.highlight:not(:last-child)", "highlight pre": "div.highlight pre", pre: ":scope > pre", "pre code": "pre code",
  code: "p code, li code", "heading code": ":is(h1, h2, h3, h4, h5, h6) code", "heading with code": ":is(h1, h2, h3, h4, h5, h6):has(code)", a: "a:not(.user-mention):not(.issue-link)", "user-mention": "a.user-mention", "issue-link": "a.issue-link",
  strong: "strong", em: "em", del: "del", "g-emoji": "g-emoji", br: "br",
  table: "table", th: "table th", td: "table td", tr: "table tr", "tr even": "table tbody tr:nth-child(2n)",
  ...Object.fromEntries(PL.map((c) => [c, `span.${c}`])),
  "task input": "li.task-list-item > input.task-list-item-checkbox",
  "task + task": ".task-list-item + .task-list-item",
  "task container": ".base-task-list-item > [class*=container__]",
  "task row": "div.position-relative[class*=task-list-item__]",
  "task row inner": "div.position-relative[class*=task-list-item__] > .position-relative",
  "task flex": "div[class*=task-list-item__]:not(.position-relative)",
  "task handle box": "[class*=left-aligned-content__]",
  "task handle": "[class*=drag-drop-container__]",
  "task items": "[class*=checkbox-items__]",
  "task checked": "[class*=taskStatusCheckbox]:checked",
  "task check::before": "[class*=taskStatusCheckbox]:checked",
  "task unchecked": "[class*=taskStatusCheckbox]:not(:checked)",
  "task text": "[class*=task-list-html__]",
  "task actions": "[class*=TaskListItemActionsContainer]",
  "task nested": "[class*=container__] [class*=container__] > ul.base-list-item",
  "task bullet": "[class*=ListItemContent__]",
};

export function readRules({ rules, props, ids }) {
  const bodies = ids.map((id) => {
    const box = document.getElementById(`issuecomment-${id}`).closest(".react-issue-comment, .timeline-comment, .js-timeline-item");
    return [...box.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
  });
  const TASKS = ".contains-task-list, .base-task-list-item";
  const out = {};
  for (const [name, sel] of Object.entries(rules)) {
    const task = name.startsWith("task ");
    for (const body of bodies) {
      if (!task && body.querySelector(TASKS)) continue;
      const el = sel === "" ? body : body.querySelector(sel);
      if (!el) continue;
      const cs = getComputedStyle(el, name.endsWith("::before") ? "::before" : null);
      out[name] = Object.fromEntries(props.map((p) => [p, cs[p]]));
      break;
    }
  }
  return out;
}
