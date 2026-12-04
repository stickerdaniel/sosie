export const ORIGIN = "https://sosie.page";

export const HOME = {
  title: "sosie: GitHub → Image",
  description: "sosie draws GitHub comments, review threads and whole reviews as images, the way github.com draws them, without a browser.",
  headline: "GitHub comments as images, without a browser",
  lede: "One Rust binary draws what github.com draws, in light and dark. No Chromium, no screenshots.",
  surfaces: { heading: "What can it draw?", text: "Five surfaces from GitHub's API, and one chart that needs no API at all." },
} as const;

export const heroAlt = (path: string, theme: "light" | "dark") =>
  `A review comment on ${path} with a suggested change that replaces a loop with one iterator, drawn by sosie in GitHub's ${theme} theme`;
