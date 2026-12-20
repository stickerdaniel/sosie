export const ORIGIN = "https://sosie.page";

export const HOME = {
  title: "sosie: Render GitHub PRs and issues for human approval",
  description: "Render draft GitHub issues, pull requests, comments and reviews as images so a human approves before an agent posts. One Rust binary, no browser.",
  headline: "Preview GitHub before posting",
  lede: "Render draft issues, pull requests, comments and reviews as images so a human approves what an agent posts. One Rust binary, no browser.",
  surfaces: {
    heading: "What sosie renders",
    text: "Five surfaces from GitHub's API, plus a metric chart.",
  },
} as const;

export const heroAlt = (path: string, theme: "light" | "dark") =>
  `A review comment on ${path} with a suggested change that replaces a loop with one iterator, drawn by sosie in GitHub's ${theme} theme`;
