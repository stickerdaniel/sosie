export const MAX_LINK = 2048;

const MAX_ID = 2n ** 64n - 1n;

const decoded = (part: string): string | undefined => {
  try {
    return decodeURIComponent(part);
  } catch {
    return undefined;
  }
};

const name = (part: string) => /^[A-Za-z0-9._-]+$/.test(part) && part !== "." && part !== "..";

const id = (digits: string) => /^\d+$/.test(digits) && BigInt(digits) > 0n && BigInt(digits) <= MAX_ID;

const tagged = (fragment: string, prefix: string) => fragment.startsWith(prefix) && id(fragment.slice(prefix.length));

export type Shape = "issue" | "pull" | "line";

function shape(segments: readonly string[], fragment: string): Shape | undefined {
  const [owner = "", repo = "", page, number = "", files, ...rest] = segments;
  if (!name(owner) || !name(repo) || !id(number) || rest.length) return undefined;
  if (files !== undefined) return files === "files" && page === "pull" && tagged(fragment, "r") ? "line" : undefined;
  if (fragment === "" || tagged(fragment, "issuecomment-")) return page === "issues" ? "issue" : page === "pull" ? "pull" : undefined;
  if (page !== "pull") return undefined;
  if (tagged(fragment, "discussion_r")) return "line";
  return tagged(fragment, "pullrequestreview-") ? "pull" : undefined;
}

const carded = (segments: readonly string[], fragment: string) =>
  segments[4] === "files" || tagged(fragment, "issuecomment-") || tagged(fragment, "discussion_r");

export function accepted(text: string): { link: string; shape: Shape; card: boolean } | undefined {
  const trimmed = text.trim();
  const link = /^[a-z][a-z0-9+.-]*:/i.test(trimmed) ? trimmed : `https://${trimmed}`;
  if (link.length > MAX_LINK || !URL.canParse(link)) return undefined;
  const url = new URL(link);
  if (url.protocol !== "https:" || url.hostname !== "github.com" || url.username || url.password || url.port) return undefined;
  const segments = url.pathname.slice(1).replace(/\/$/, "").split("/").map(decoded);
  const fragment = decoded(url.hash.slice(1));
  if (fragment === undefined || !segments.every((segment) => segment !== undefined)) return undefined;
  const kind = shape(segments, fragment);
  if (!kind) return undefined;
  url.search = "";
  return { link: url.href, shape: kind, card: carded(segments, fragment) };
}
