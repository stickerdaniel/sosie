import { OPERATOR, postalLines, shownEmail } from "./legal.ts";

const REPOSITORY = "https://github.com/stickerdaniel/sosie";

export type Inline = string | { text: string; href: string };
export type Block = { heading: string; paragraphs: readonly (readonly Inline[])[] };
export type Page = { path: `/${string}`; title: string; description: string; headline: string; blocks: readonly Block[] };

const postal = [postalLines.join(", ") + "."];

export const ABOUT = {
  path: "/about",
  title: "About sosie: Human-in-the-loop GitHub contributions",
  description: "Why sosie exists, who builds it and what it costs. Maintainers get AI-generated issues and pull requests that no human read.",
  headline: "About sosie",
  blocks: [
    {
      heading: "Why it exists",
      paragraphs: [
        ["Maintainers get AI-generated issues, pull requests and comments that no human read before they were posted. The sosie skill has an agent show its user each draft as GitHub will draw it, and post only after an explicit yes. My own agents ask me that way on Telegram."],
        ["sosie builds on ", { text: "xeet", href: "https://github.com/rauchg/xeet" }, ", Guillermo Rauch's renderer for X posts, and adapts its line breaking, text layout and paint code."],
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
          "Nothing. sosie is licensed under the Apache License 2.0. The ",
          { text: "source", href: REPOSITORY },
          ", ",
          { text: "agent skill", href: `${REPOSITORY}/blob/main/skills/sosie/SKILL.md` },
          " and ",
          { text: "releases", href: `${REPOSITORY}/releases` },
          " live on GitHub.",
        ],
      ],
    },
  ],
} as const satisfies Page;

export const CONTACT = {
  path: "/contact",
  title: "Contact sosie: Email, bug reports and security",
  description: "Email Daniel Sticker, report a GitHub rendering difference, disclose a vulnerability or contribute to sosie.",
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
          ". Include the public GitHub link, or a small example without private data, and your sosie version so I can diff it against github.com.",
        ],
      ],
    },
    {
      heading: "A security problem",
      paragraphs: [
        [
          "Report vulnerabilities privately on GitHub as ",
          { text: "SECURITY.md", href: `${REPOSITORY}/blob/main/.github/SECURITY.md` },
          " describes. Keep them out of public issues.",
        ],
      ],
    },
    {
      heading: "I want to change sosie",
      paragraphs: [
        [
          "Pull requests are welcome. ",
          { text: "CONTRIBUTING.md", href: `${REPOSITORY}/blob/main/.github/CONTRIBUTING.md` },
          " lists the toolchain and checks. sosie tests its output against Chromium, so most debates end in a pixel diff.",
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

const AUTHORIZED = { text: "authorized apps settings", href: "https://github.com/settings/applications" };

const signIn: Block = {
  heading: "Signing in with GitHub",
  paragraphs: [
    ["Signing in is optional. The demo offers it only when GitHub's hourly limit for your network address has too few requests left for your link. The sign-in asks GitHub for no scope, so it reads public data only."],
    [
      "After you sign in, sosie.page keeps an encrypted session cookie that only its /auth endpoints receive, for up to 6 months without use. While the page is open, it holds an 8-hour GitHub access token in memory. During the round trip to GitHub, the tab keeps a one-time verifier in sessionStorage. Three more cookies tell open tabs whether you are signed in, whether a sign-in is starting and whether a sign-out is pending. They hold no token.",
    ],
    [
      'A sign-out is confirmed only when the page says "Signed out". sosie.page has then deleted this browser\'s encrypted session and asked GitHub to revoke the last access token it knows. While the page says "Signing out…", "Sign-out is not confirmed yet" or "Sign-out is not confirmed in this tab", that tab has no confirmation. While the pending sign-out is still stored, sosie.page tries again at your next visit. If no attempt succeeds before the browser drops the pending sign-out, after at most 7 days in Safari and up to 6 months elsewhere, the browser can still hold the encrypted cookie and can be signed in again at a later visit.',
    ],
    [
      'If you cannot get "Signed out", clear the site data for sosie.page or remove the app in GitHub\'s ',
      AUTHORIZED,
      ". Sign-out does not revoke the app's authorization and does not guarantee that GitHub invalidates the refresh token. You can do both in the same settings.",
    ],
  ],
};

const shortOff = "sosie.page sets no cookies and runs no analytics.";
const shortOn = "sosie.page runs no analytics and sets cookies only when you sign in with GitHub.";

export const privacyPage = (demo: boolean) =>
  ({
  path: "/privacy",
  title: "sosie Privacy: What sosie.page logs and stores",
  description: `${demo ? shortOn : shortOff} What Cloudflare logs and what stays in your browser.`,
  headline: "What happens to my data?",
  blocks: [
    {
      heading: "The short answer",
      paragraphs: [[`${demo ? shortOn : shortOff} I keep no visitor records. The law still asks for the details, so here they are.`]],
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
    ...(demo ? [signIn] : []),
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
