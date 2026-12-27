export type Tile = { id: string; title: string; text: string; alt: string; span: "third" | "half" | "full" };

export const TILES: readonly Tile[] = [
  {
    id: "issue-comment",
    title: "Issue comment",
    text: "Avatar, badges and body, in GitHub's issue box.",
    alt: "An issue comment with a Python block, drawn by sosie",
    span: "third",
  },
  {
    id: "pull-request-comment",
    title: "Pull request comment",
    text: "A comment as it sits on a pull request page, header included.",
    alt: "A pull request comment with three headings and a numbered list, drawn by sosie",
    span: "third",
  },
  {
    id: "markdown-body",
    title: "Markdown body",
    text: "An issue or pull request description, or any other Markdown.",
    alt: "Release notes with a heading, a list, a mention, an emoji and a line of Rust, drawn by sosie",
    span: "third",
  },
  {
    id: "review",
    title: "Review",
    text: "Summary line, review body and every inline thread.",
    alt: "A whole review with its summary line, body and five threads, drawn by sosie",
    span: "half",
  },
  {
    id: "review-comment",
    title: "Review comment",
    text: "One inline thread with file path, diff lines and the suggested change.",
    alt: "One review thread on src/client.ts with diff rows and a suggested change, drawn by sosie",
    span: "half",
  },
  {
    id: "metric-chart",
    title: "Metric chart",
    text: "Before and after bars in GitHub's colors. No token needed.",
    alt: "Metric bars for First Contentful Paint, Lighthouse score and throughput, drawn by sosie",
    span: "full",
  },
];
