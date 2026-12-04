export type Tile = { id: string; title: string; text: string; alt: string; span: "third" | "half" | "full" };

export const TILES: readonly Tile[] = [
  {
    id: "issue-comment",
    title: "Issue comment",
    text: "The box, avatar, badges and body of an issue page.",
    alt: "An issue comment with a Python block, drawn by sosie",
    span: "third",
  },
  {
    id: "pull-request-comment",
    title: "Pull request comment",
    text: "The pull request page's own header: author, commented, time.",
    alt: "A pull request comment with three headings and a numbered list, drawn by sosie",
    span: "third",
  },
  {
    id: "markdown-body",
    title: "Markdown body",
    text: "The body alone, with GitHub's mentions, emoji and syntax colors.",
    alt: "Release notes with a heading, a list, a mention, an emoji and a line of Rust, drawn by sosie",
    span: "third",
  },
  {
    id: "review",
    title: "Review",
    text: "The summary line, the review body and every thread.",
    alt: "A whole review with its summary line, body and five threads, drawn by sosie",
    span: "half",
  },
  {
    id: "review-comment",
    title: "Review comment",
    text: "One thread: path, diff rows, line numbers and the suggested change.",
    alt: "One review thread on src/client.ts with diff rows and a suggested change, drawn by sosie",
    span: "half",
  },
  {
    id: "metric-chart",
    title: "Metric chart",
    text: "Before and after numbers as bars in GitHub's colors. A chart needs no API and no token.",
    alt: "Metric bars for First Contentful Paint, Lighthouse score and throughput, drawn by sosie",
    span: "full",
  },
];
