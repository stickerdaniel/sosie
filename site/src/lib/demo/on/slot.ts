type Shape = "issue" | "pull" | "line";

const WIDTHS: Record<Shape, Record<number, number>> = {
  issue: { 390: 358, 1011: 699 },
  pull: { 390: 358, 1011: 627 },
  line: { 390: 318, 1011: 587 },
};
const PRIOR: Record<number, number> = { 390: 400, 1011: 337 };

function shape(link: string): Shape {
  const { pathname, hash } = new URL(link);
  const [, , , page, , files] = pathname.split("/");
  if (page === "issues") return "issue";
  return files === "files" || hash.startsWith("#discussion_r") ? "line" : "pull";
}

export const slot = (link: string, view: number) => ({ width: WIDTHS[shape(link)][view]!, height: PRIOR[view]! });
