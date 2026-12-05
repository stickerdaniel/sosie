export function installTasks() {
  const HYDRATED = ".base-task-list-item";
  const ROW = "[class*=checkbox-items__]";
  const BULLET = "li[class*=bullet-task-item__]";
  const TEXT = "[class*=task-list-html__]";
  const CONTENT = "[class*=ListItemContent__]";
  const LISTS = "ul.contains-task-list, ol.contains-task-list";
  const norm = (s) => s.replace(/\s+/g, " ").trim();
  const ownText = (li) => {
    const copy = li.cloneNode(true);
    for (const l of copy.querySelectorAll(LISTS)) l.remove();
    return norm(copy.textContent);
  };
  const visible = (e) => {
    const q = e.getBoundingClientRect();
    const s = getComputedStyle(e);
    return q.width > 0 && q.height > 0 && s.visibility !== "hidden" && s.display !== "none";
  };
  window.sosieTasks = {
    ROW,
    TEXT,
    blockTag(el) {
      if (!el.closest(HYDRATED)) return el.tagName.toLowerCase();
      if (el.matches(ROW)) return "task";
      if (el.matches(BULLET)) return "li";
      if (el.matches("p")) return "p";
      return null;
    },
    textTag(el) {
      return el.matches(TEXT) ? "task" : el.tagName.toLowerCase();
    },
    boxes(body, rel) {
      return [...body.querySelectorAll("input[type=checkbox]")].filter(visible).map((i) => ({ checked: i.checked, ...rel(i.getBoundingClientRect()) }));
    },
    identity(root) {
      const out = [];
      for (const list of root.querySelectorAll(LISTS)) {
        if (list.parentElement?.closest(LISTS)) continue;
        if (list.querySelector(HYDRATED)) {
          for (const el of list.querySelectorAll(`${ROW}, ${BULLET}`)) {
            const input = el.matches(ROW) ? el.querySelector("input[type=checkbox]") : null;
            const text = el.matches(ROW) ? el.querySelector(TEXT).textContent : (el.querySelector(CONTENT) ?? el).textContent;
            out.push({ text: norm(text), checked: input ? input.checked : null });
          }
        } else {
          for (const li of list.querySelectorAll("li")) {
            const input = li.querySelector(":scope > input[type=checkbox], :scope > p:first-of-type > input[type=checkbox]");
            out.push({ text: ownText(li), checked: input ? input.hasAttribute("checked") || input.checked : null });
          }
        }
      }
      return JSON.stringify(out);
    },
    shape(root) {
      const out = [];
      const walk = (n) => {
        for (const c of n.children) {
          if (c.classList.contains("zeroclipboard-container")) continue;
          out.push(c.tagName.toLowerCase());
          if (c.matches(LISTS)) continue;
          walk(c);
        }
      };
      walk(root);
      return out.join(" ");
    },
  };
}
