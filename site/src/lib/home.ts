export const ORIGIN = "https://sosie.page";

export const HOME = {
  title: "sosie: Render GitHub PRs and issues for human approval",
  description: "Render draft GitHub issues, pull requests, comments and reviews as images so a human approves them before an agent posts. One Rust binary, no browser.",
  headline: "Preview your GitHub drafts",
  lede: "Render draft issues, pull requests, comments and reviews as images so a human approves them before an agent posts. One Rust binary, no browser.",
  surfaces: {
    heading: "What sosie renders",
    text: "Five views from GitHub's API, plus metric charts.",
  },
} as const;

export const heroAlt = (path: string, theme: "light" | "dark") =>
  `A review comment on ${path} with a suggested change that replaces a loop with one iterator, drawn by sosie in GitHub's ${theme} theme`;
