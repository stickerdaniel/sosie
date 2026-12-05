export const MEDIA_HOSTS = [
  "https://camo.githubusercontent.com/",
  "https://private-user-images.githubusercontent.com/",
  "https://user-images.githubusercontent.com/",
  "https://github.githubassets.com/",
];

const URL_IN_TEXT = /https:\/\/[^\s"'<>]+/g;

export const key = (url) => url.split(/[?#]/)[0];

export const isMedia = (url) => MEDIA_HOSTS.some((host) => url.startsWith(host));

export function redact(text) {
  return text.replace(URL_IN_TEXT, (url) => (isMedia(url) ? key(url) : url));
}

export function sources(html) {
  const out = [];
  for (const [, tag, attrs] of html.matchAll(/<(img|source)\b([^>]*)>/g)) {
    const attr = tag === "img" ? "src" : "srcset";
    const value = attrs.match(new RegExp(`\\s${attr}="([^"]*)"`))?.[1]?.split(/\s+/)[0];
    if (value) out.push(value.replaceAll("&amp;", "&"));
  }
  return out;
}
