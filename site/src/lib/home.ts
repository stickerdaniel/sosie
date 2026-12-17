export const ORIGIN = "https://sosie.page";

export const HOME = {
  title: "sosie: Render GitHub issues, pull requests, comments and reviews as images",
  description: "sosie renders GitHub issues, pull requests, comments, reviews and metric charts as images in one Rust binary. No browser, no screenshots. Preview what your agents post before it goes live.",
  headline: "GitHub → Image",
  lede: "One Rust binary draws issues, pull requests, comments, reviews and charts. No browser, no screenshots. Preview what your agents post before it goes live.",
  surfaces: { heading: "What can it draw?", text: "Five surfaces from GitHub's API, and one chart that needs no API at all." },
} as const;

export const heroAlt = (path: string, theme: "light" | "dark") =>
  `A review comment on ${path} with a suggested change that replaces a loop with one iterator, drawn by sosie in GitHub's ${theme} theme`;
