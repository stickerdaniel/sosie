export const ORIGIN = "https://sosie.page";

export const HOME = {
  title: "sosie: Render GitHub PRs and issues for human approval",
  description: "Keep a human in the loop on AI-generated pull requests and issues. sosie renders GitHub drafts as images so contributors approve what agents post.",
  headline: "Human-approved GitHub posts",
  lede: "Keep a human in the loop on AI-generated PRs and issues. sosie renders GitHub drafts as exact images so contributors approve before agents post. One Rust binary, no browser.",
  surfaces: {
    heading: "What GitHub drafts can sosie render as images?",
    text: "Five GitHub surfaces for human-in-the-loop review, plus before-and-after metric charts that need no API at all. Still no headless Chrome.",
  },
} as const;

export const heroAlt = (path: string, theme: "light" | "dark") =>
  `A review comment on ${path} with a suggested change that replaces a loop with one iterator, drawn by sosie in GitHub's ${theme} theme`;
