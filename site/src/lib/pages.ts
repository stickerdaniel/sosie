import { OPERATOR, postalLines, shownEmail } from "./legal.ts";

const REPOSITORY = "https://github.com/stickerdaniel/sosie";

export type Inline = string | { text: string; href: string };
export type Block = { heading: string; paragraphs: readonly (readonly Inline[])[] };
export type Page = { path: `/${string}`; title: string; description: string; headline: string; blocks: readonly Block[] };

const postal = [postalLines.join(", ") + "."];

export const ABOUT = {
  path: "/about",
  title: "About sosie",
  description: "What sosie is, who builds it and what it costs.",
  headline: "Who makes sosie?",
  blocks: [
    {
      heading: "What is sosie?",
      paragraphs: [
        ["sosie is a command-line tool that turns GitHub into images. It draws comments, review threads, whole reviews and Markdown bodies in GitHub's light and dark themes, and metric charts in GitHub's colors."],
        ["One Rust binary does the work. It starts no browser and takes no screenshot, so it runs anywhere a shell runs, CI and agent sandboxes included."],
        ["sosie builds on ", { text: "xeet", href: "https://github.com/rauchg/xeet" }, ", Guillermo Rauch's renderer for X posts, and adapts its line breaking, text layout and paint code."],
      ],
    },
    {
      heading: "Why does it exist?",
      paragraphs: [
        ["Agents write a lot of GitHub comments, and an agent cannot see how one looks until it is posted. sosie shows the comment first, so the agent can check its own work as an image."],
        ["You can read that image too. Before an agent posts a comment, a review or a PR description, it sends you the image and waits for your OK. My own agents ask me that way on Telegram."],
        ["It also brings a GitHub comment to places without GitHub's renderer: a PNG for Slack, an email or a social card."],
      ],
    },
    {
      heading: "Who builds it?",
      paragraphs: [
        [`I'm ${OPERATOR.name}, and I build sosie on my own in Aachen, Germany. That's one person matching github.com pixel by pixel, which is exactly as relaxing as it sounds.`],
      ],
    },
    {
      heading: "What does it cost?",
      paragraphs: [
        [
          "Nothing. sosie is open source under the Apache License 2.0. The ",
          { text: "source", href: REPOSITORY },
          ", the issues and every ",
          { text: "release", href: `${REPOSITORY}/releases` },
          " live on GitHub.",
        ],
      ],
    },
  ],
} as const satisfies Page;

export const CONTACT = {
  path: "/contact",
  title: "Contact: sosie",
  description: "How to reach the person behind sosie, report a bug or a vulnerability.",
  headline: "How do I reach you?",
  blocks: [
    {
      heading: "Email",
      paragraphs: [[`Write to ${shownEmail}. I read every email myself, and there is no one else to forward it to.`]],
    },
    {
      heading: "A render looks wrong",
      paragraphs: [
        [
          "Open an issue with the ",
          { text: "issue form", href: `${REPOSITORY}/issues/new/choose` },
          ". Add the public GitHub link, or a small example that holds nothing private, and the sosie version. With those I can draw the same image and compare it with github.com.",
        ],
      ],
    },
    {
      heading: "A security problem",
      paragraphs: [
        [
          "Report a vulnerability through GitHub's private vulnerability reporting, as ",
          { text: "SECURITY.md", href: `${REPOSITORY}/blob/main/.github/SECURITY.md` },
          " describes. Please keep it out of public issues.",
        ],
      ],
    },
    {
      heading: "I want to change sosie",
      paragraphs: [
        [
          "Pull requests are welcome. ",
          { text: "CONTRIBUTING.md", href: `${REPOSITORY}/blob/main/.github/CONTRIBUTING.md` },
          " lists the toolchain and the checks. sosie measures its output against Chromium, so most debates end in a pixel diff.",
        ],
      ],
    },
    {
      heading: "Who runs this site?",
      paragraphs: [postal, [`Email: ${shownEmail}.`]],
    },
  ],
} as const satisfies Page;

const browserOff: Inline[] = ["Apart from those error reports, the pages load fonts, images and scripts from sosie.page only. They send no request to GitHub or to any other host."];

const browserOn: Inline[] = [
  "Apart from those error reports, the pages load fonts, images and scripts from sosie.page only. After the home page loads, it also loads the renderer from sosie.page. When you render a link in the demo, your browser asks api.github.com and avatars.githubusercontent.com for that comment or review, under ",
  { text: "GitHub's privacy statement", href: "https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement" },
  ", and loads fonts from sosie.page when the text needs them. Your browser draws the image itself, and sosie.page stores neither the link nor the image. The page puts the link into its address as ?url=, so a reload or a shared address sends the link to sosie.page like any other address.",
];

export const privacyPage = (demo: boolean) =>
  ({
  path: "/privacy",
  title: "Privacy: sosie",
  description: "sosie.page sets no cookies and runs no analytics. What the host sees and what stays in your browser.",
  headline: "What happens to my data?",
  blocks: [
    {
      heading: "The short answer",
      paragraphs: [["sosie.page sets no cookies and runs no analytics. I keep no records about visitors. The law still asks for the details, so here they are."]],
    },
    {
      heading: "Who is responsible?",
      paragraphs: [postal, [`Email: ${shownEmail}.`]],
    },
    {
      heading: "Hosting",
      paragraphs: [
        [
          "Cloudflare Pages serves this site. Each request reaches Cloudflare with your IP address, the page, the time and your browser's user agent. Cloudflare uses them to deliver the site and protect it from attacks. Cloudflare also asks your browser to report failed connections to Cloudflare. The legal basis is Art. 6(1)(f) GDPR: a site cannot reach you without a host. ",
          { text: "Cloudflare's privacy policy", href: "https://www.cloudflare.com/privacypolicy/" },
          " covers this data.",
        ],
      ],
    },
    {
      heading: "In your browser",
      paragraphs: [
        demo ? browserOn : browserOff,
        ["The site keeps your light or dark theme in your browser's local storage. Your browser then loads the images for that theme from sosie.page."],
        ["The install scripts download sosie from GitHub's release servers, so GitHub sees that download under its own privacy statement."],
      ],
    },
    {
      heading: "Your rights",
      paragraphs: [
        [
          `Under the GDPR you can ask for access to your data, its correction or deletion, restrict or object to its processing, and complain to a data protection authority. Email ${shownEmail} for any of it.`,
        ],
      ],
    },
  ],
}) as const satisfies Page;

export const PRIVACY = privacyPage(false);

export const pagesFor = (demo: boolean) => [ABOUT, CONTACT, privacyPage(demo)] as const;

export const PAGES = pagesFor(false);
