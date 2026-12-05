export const MEDIA_HOSTS = [
  "https://camo.githubusercontent.com/",
  "https://private-user-images.githubusercontent.com/",
  "https://user-images.githubusercontent.com/",
  "https://github.githubassets.com/",
];

const URL_IN_TEXT = /https:\/\/[^\s"'<>\\]+/g;

export const key = (url) => url.split(/[?#]/)[0];

export const isMedia = (url) => MEDIA_HOSTS.some((host) => url.startsWith(host));

export function redact(text) {
  return text.replace(URL_IN_TEXT, (url) => (isMedia(url) ? key(url) : url));
}

export const recorded = (bytes, type) => (type?.includes("json") ? Buffer.from(redact(bytes.toString("utf8"))) : bytes);

export function sources(html) {
  const out = [];
  for (const [, tag, attrs] of html.matchAll(/<(img|source)\b([^>]*)>/g)) {
    const attr = tag === "img" ? "src" : "srcset";
    const value = attrs.match(new RegExp(`\\s${attr}="([^"]*)"`))?.[1]?.split(/\s+/)[0];
    if (value) out.push(value.replaceAll("&amp;", "&"));
  }
  return out;
}

export const MAX_MEDIA_BYTES = 10 << 20;
const MAX_REDIRECTS = 3;
const REDIRECTS = new Set([301, 302, 303, 307, 308]);

export async function download(url, get = fetch) {
  let at = url;
  for (let hop = 0; hop <= MAX_REDIRECTS; hop += 1) {
    if (!isMedia(at)) throw new Error(`${key(url)} redirects outside the image hosts`);
    const res = await get(at, { headers: { "user-agent": "sosie-seed" }, redirect: "manual" });
    if (REDIRECTS.has(res.status)) {
      const location = res.headers.get("location");
      if (!location) throw new Error(`${key(url)}: HTTP ${res.status} without a Location`);
      at = new URL(location, at).href;
      continue;
    }
    if (!res.ok) return res.status >= 400 ? "broken" : "unfetched";
    const chunks = [];
    let size = 0;
    for await (const chunk of res.body ?? []) {
      size += chunk.length;
      if (size > MAX_MEDIA_BYTES) throw new Error(`${key(url)} holds more than ${MAX_MEDIA_BYTES} bytes`);
      chunks.push(chunk);
    }
    return Buffer.concat(chunks);
  }
  throw new Error(`${key(url)} redirects more than ${MAX_REDIRECTS} times`);
}

export function unready(f, images) {
  if (!f.media) return [];
  if (!images.length) return [`${f.key}: no image shows`];
  return images.flatMap((img) => {
    const want = img.src ? f.media[key(img.src)] : undefined;
    if (!want) return [`${f.key}: an image shows ${img.src ? key(img.src) : "no source"}, no pinned source`];
    if (!img.complete || (want === "broken") !== (img.natural[0] === 0)) return [`${f.key}: ${key(img.src)} ${img.natural[0] === 0 ? "broken" : "loaded"}, fixture ${want}`];
    return [];
  });
}
