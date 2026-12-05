export const MAX_LINK = 2048;

export function accepted(text: string): string | undefined {
  const trimmed = text.trim();
  const link = /^[a-z][a-z0-9+.-]*:/i.test(trimmed) ? trimmed : `https://${trimmed}`;
  if (link.length > MAX_LINK || !URL.canParse(link)) return undefined;
  const url = new URL(link);
  if (url.protocol !== "https:" || url.hostname !== "github.com" || url.username || url.password || url.port) return undefined;
  url.search = "";
  return url.href;
}
