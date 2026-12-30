import type { Fallback } from "#lib/sosie/job.ts";
import type { Failure } from "#lib/sosie/driver.ts";

export const WARNING_COPY = {
  "unsupported-element": "Part of the comment uses markup the renderer does not draw yet.",
  "unknown-element": "Part of the comment uses markup the renderer does not know.",
  "rtl-unsupported": "Right-to-left text is drawn left to right.",
  "glyph-missing": "Some characters have no glyph in the renderer's fonts, so their shapes are missing.",
  "missing-media": "Images are not drawn in the browser demo. The CLI draws them.",
  "invalid-svg": "An SVG image is not valid XML, so GitHub shows a broken image.",
  "suggestion-unresolved": "A suggested change could not be matched to the file and shows without its diff.",
  "suggestion-word-marks-approximate": "The word marks in a suggested change are approximate.",
  "suggestion-highlight-approximate": "The syntax colours in a suggested change are approximate.",
  "highlight-unavailable": "A code block has no syntax colours.",
  "avatar-missing": "An avatar could not be loaded and shows as a placeholder.",
  "avatar-column-unsupported": "The avatar column is not drawn at this width.",
  "author-association-unknown": "GitHub sent no author role, so the role label is missing.",
  "header-special-unsupported": "A special header line is drawn as plain text.",
  "copilot-suggestion-unsupported": "A Copilot review comment shows without its title, AI notice and any suggested fix, which GitHub's API does not return.",
  "thread-state-unknown": "GitHub told the demo nothing about resolved threads, so every thread is drawn open.",
  "outdated-hunk-partial": "An outdated thread's diff came without its full hunk, so word marks may differ.",
  "reactions-unknown": "GitHub told the demo nothing about the review's reactions, so the review box shows none.",
  "reference-title-unknown": "GitHub told the demo nothing about a reference in a list, so it shows as a plain number.",
  "overflow-clipped": "Some content was wider than the image and is clipped.",
  "review-summary-derived": "The review summary is rebuilt from its comments.",
  "review-size-unverified": "The review's size could not be checked against GitHub.",
  "write-unverified": "The image was not checked after it was written.",
  "review-comment-own-review": "This review comment is drawn inside its own review.",
  "repository-renamed": "The repository has a new name; the image uses it.",
} as const;

const FETCH_COPY = {
  "fetch-refused": "The demo only talks to api.github.com and avatars.githubusercontent.com, and GitHub pointed elsewhere.",
  "fetch-timeout": "GitHub took more than 10 seconds to answer one request.",
  "response-too-large": "GitHub's answer was larger than 16 MiB.",
  "budget-exceeded": "The link needs more GitHub requests than the demo allows.",
  "fetch-failed": "The request to GitHub failed. Check your connection and try again.",
} as const satisfies Record<Failure, string>;

export const ERROR_COPY: Record<string, string> = {
  ...FETCH_COPY,
  "url-unsupported": "Paste a link to a GitHub issue comment, pull request comment, review comment or review.",
  "reply-unsupported": "Replies in a review thread are not supported yet. Link the thread's first comment.",
  "link-mismatch": "The link's parts do not belong together on GitHub.",
  "request-budget-exceeded": "This link needs more than 30 GitHub requests, which is more than the demo allows.",
  "review-outdated": "The review comment no longer fits the pull request's diff.",
  "rate-limited": "GitHub's hourly limit for your network is used up.",
  "auth-changed": "The sign-in changed, submit again.",
  "auth-unavailable": "The GitHub sign-in is temporarily unavailable. Retry, or sign out to continue without it.",
  "rate-limited-secondary": "GitHub asked for a pause after too many requests in a short time.",
  forbidden: "GitHub refused access to this link.",
  "not-found-or-private": "GitHub found nothing public at this link. The demo reads only public repositories.",
  "login-required": "GitHub only shows this to signed-in users.",
  "github-status": "GitHub answered with an error.",
  "github-answer": "GitHub's answer did not have the expected shape.",
  "resolved-too-large": "The comment is too large for the demo.",
  "stale-commit": "The pull request moved on since this comment, so its code is no longer at the head.",
  "file-without-patch": "GitHub sent no diff for the file this comment is on.",
  "input-too-large": "The comment is too large for the demo.",
  "json-syntax": "The comment data could not be read.",
  "unknown-kind": "The comment data could not be read.",
  "unknown-field": "The comment data could not be read.",
  "invalid-input": "The comment data could not be read.",
  "dpr-out-of-range": "The image size is out of range.",
  "size-invalid": "The image size is out of range.",
  "output-too-large": "The image would be too large to draw.",
  "file-too-large": "The file is too large to draw.",
  "html-too-large": "The comment is too large to draw.",
  "nesting-too-deep": "The comment nests too deeply to draw.",
  "width-out-of-range": "The image width is out of range.",
  "font-scale-out-of-range": "The font size is out of range.",
  "font-size-out-of-range": "The font size is out of range.",
  "page-y-out-of-range": "The comment is too long to draw.",
  "image-too-large": "An image in the comment is too large.",
  "image-unsupported": "An image in the comment has a format the renderer does not read.",
  "image-corrupt": "An image in the comment could not be read.",
  "encode-failed": "The image could not be encoded.",
  "font-unknown": "A font file could not be read.",
  "font-invalid": "A font file could not be read.",
  "module-failed": "The renderer could not load. Check your connection and try again.",
  "worker-failed": "The renderer stopped. Try again.",
  "png-invalid": "The image could not be shown.",
  "pack-unknown": "The comment needs a font or word list the site does not publish.",
  "pack-missing": "The comment needs a font or word list that did not load. Try again.",
};

const FALLBACK_REASON = {
  "pack-failed": "could not be loaded",
  "pack-invalid": "did not match its checksum",
  "pack-stopped": "was not loaded",
} as const satisfies Record<Fallback["reason"], string>;

export const fallbackCopy = ({ file, reason }: Pick<Fallback, "file" | "reason">): string =>
  `The ${file.endsWith(".dict") ? "word list" : "font"} for these characters ${FALLBACK_REASON[reason]}, so the comment shows as text.`;

export const CLIP_HINT = "Try Wide for a wider image.";

const warningCopy = (code: string): string => (Object.hasOwn(WARNING_COPY, code) ? WARNING_COPY[code as keyof typeof WARNING_COPY] : `Something went wrong (${code})`);

export const SIGN_IN_NOTICE = {
  "reactions-unknown": "Sign in to show the review's reactions.",
  "thread-state-unknown": "Sign in to show which threads are resolved.",
  "reference-title-unknown": "Sign in to show titles for references in a list.",
} as const satisfies Partial<Record<keyof typeof WARNING_COPY, string>>;

const NEED_SIGN_IN: readonly string[] = Object.keys(SIGN_IN_NOTICE);

const REVIEW_CODES: readonly string[] = ["reactions-unknown", "thread-state-unknown"] satisfies (keyof typeof SIGN_IN_NOTICE)[];

const wholeReview = (codes: readonly string[]): boolean => REVIEW_CODES.every((code) => codes.includes(code));

export const SIGN_IN_WARNING = "Review reactions and resolved threads need a GitHub sign-in. This image shows no review reactions and draws every thread open.";

export const REVIEW_NOTICE = "Without sign-in, this review shows no reactions and draws every thread open.";

export const LIMIT_NOTICE = {
  title: "GitHub's hourly limit is used up",
  lead: "Without sign-in, GitHub allows 60 requests an hour.",
  action: "Sign in for 5,000 an hour",
} as const;

export function signInNotice(codes: readonly string[]): string | undefined {
  const merged = wholeReview(codes);
  const single = Object.entries(SIGN_IN_NOTICE).filter(([code]) => codes.includes(code) && !(merged && REVIEW_CODES.includes(code)));
  return [...(merged ? [REVIEW_NOTICE] : []), ...single.map(([, text]) => text)].join(" ") || undefined;
}

export function resetsIn(seconds: number | undefined): string {
  if (seconds === undefined || seconds <= 0) return "";
  const whole = Math.max(1, Math.ceil(seconds / 60));
  return `The limit resets in ${whole} ${whole === 1 ? "minute" : "minutes"}.`;
}

export function warningLines(codes: readonly string[], { signedIn, noticed, narrow }: { signedIn: boolean; noticed: boolean; narrow: boolean }): string[] {
  const merged = !signedIn && wholeReview(codes);
  const line = (code: string) => {
    if (noticed && NEED_SIGN_IN.includes(code)) return undefined;
    if (merged && REVIEW_CODES.includes(code)) return SIGN_IN_WARNING;
    return code === "overflow-clipped" && narrow ? `${warningCopy(code)} ${CLIP_HINT}` : warningCopy(code);
  };
  return [...new Set(codes.map(line).filter((text) => text !== undefined))];
}

export const errorCopy = (code: string): string => ERROR_COPY[code] ?? `Something went wrong (${code})`;

export const minutes = (seconds: number): string => {
  const whole = Math.max(1, Math.ceil(seconds / 60));
  return `${whole} min`;
};
