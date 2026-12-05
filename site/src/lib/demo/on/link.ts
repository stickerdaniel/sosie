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

function known(segments: readonly string[], fragment: string): boolean {
  const [owner = "", repo = "", page, number = "", files, ...rest] = segments;
  if (!name(owner) || !name(repo) || !id(number) || rest.length) return false;
  if (files !== undefined) return files === "files" && page === "pull" && tagged(fragment, "r");
  if (page !== "issues" && page !== "pull") return false;
  if (fragment === "" || tagged(fragment, "issuecomment-")) return true;
  return page === "pull" && (tagged(fragment, "discussion_r") || tagged(fragment, "pullrequestreview-"));
}

export function accepted(text: string): string | undefined {
  const trimmed = text.trim();
  const link = /^[a-z][a-z0-9+.-]*:/i.test(trimmed) ? trimmed : `https://${trimmed}`;
  if (link.length > MAX_LINK || !URL.canParse(link)) return undefined;
  const url = new URL(link);
  if (url.protocol !== "https:" || url.hostname !== "github.com" || url.username || url.password || url.port) return undefined;
  const segments = url.pathname.slice(1).replace(/\/$/, "").split("/").map(decoded);
  const fragment = decoded(url.hash.slice(1));
  if (fragment === undefined || !segments.every((segment) => segment !== undefined)) return undefined;
  if (!known(segments, fragment)) return undefined;
  url.search = "";
  return url.href;
}
