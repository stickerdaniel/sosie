export type Tile = { id: string; title: string; text: string; alt: string; span: "third" | "half" | "full" };

export const TILES: readonly Tile[] = [
  {
    id: "issue-comment",
    title: "Issue comment",
    text: "Box, avatar, badges and body, so a human checks every issue reply before it lands.",
    alt: "An issue comment with a Python block, drawn by sosie",
    span: "third",
  },
  {
    id: "pull-request-comment",
    title: "Pull request comment",
    text: "The pull request comment header and body, ready for a quick human OK before posting.",
    alt: "A pull request comment with three headings and a numbered list, drawn by sosie",
    span: "third",
  },
  {
    id: "markdown-body",
    title: "Markdown body",
    text: "New issue and PR bodies with mentions, emoji and syntax colors, checked before they're opened.",
    alt: "Release notes with a heading, a list, a mention, an emoji and a line of Rust, drawn by sosie",
    span: "third",
  },
  {
    id: "review",
    title: "Review",
    text: "Summary line, body and every thread in one image, so no surprise nitpick ships unapproved.",
    alt: "A whole review with its summary line, body and five threads, drawn by sosie",
    span: "half",
  },
  {
    id: "review-comment",
    title: "Review comment",
    text: "File path, diff rows, line numbers and suggested changes, checked by a human first.",
    alt: "One review thread on src/client.ts with diff rows and a suggested change, drawn by sosie",
    span: "half",
  },
  {
    id: "metric-chart",
    title: "Metric chart",
    text: "Before-and-after numbers as bars in GitHub's colors, so pull requests back claims with data. Runs offline with no token.",
    alt: "Metric bars for First Contentful Paint, Lighthouse score and throughput, drawn by sosie",
    span: "full",
  },
];
