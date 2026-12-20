export type Tile = { id: string; title: string; text: string; alt: string; span: "third" | "half" | "full" };

export const TILES: readonly Tile[] = [
  {
    id: "issue-comment",
    title: "Issue comment",
    text: "Avatar, badges and body inside a GitHub issue box.",
    alt: "An issue comment with a Python block, drawn by sosie",
    span: "third",
  },
  {
    id: "pull-request-comment",
    title: "Pull request comment",
    text: "Includes the PR header with author, timestamp and comment body.",
    alt: "A pull request comment with three headings and a numbered list, drawn by sosie",
    span: "third",
  },
  {
    id: "markdown-body",
    title: "Markdown body",
    text: "Just the rendered Markdown, with mentions, emoji and syntax highlighting.",
    alt: "Release notes with a heading, a list, a mention, an emoji and a line of Rust, drawn by sosie",
    span: "third",
  },
  {
    id: "review",
    title: "Review",
    text: "Covers the summary line, review body and every inline thread.",
    alt: "A whole review with its summary line, body and five threads, drawn by sosie",
    span: "half",
  },
  {
    id: "review-comment",
    title: "Review comment",
    text: "Single inline thread showing file path, diff lines and suggested changes.",
    alt: "One review thread on src/client.ts with diff rows and a suggested change, drawn by sosie",
    span: "half",
  },
  {
    id: "metric-chart",
    title: "Metric chart",
    text: "Plots before-and-after bars in GitHub's colors, with no API token.",
    alt: "Metric bars for First Contentful Paint, Lighthouse score and throughput, drawn by sosie",
    span: "full",
  },
];
