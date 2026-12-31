use crate::model::{image_bytes, Image, Resolved, MAX_INPUT_BYTES};
use crate::path::percent_decoded;
use crate::url::{segments, Repo};
use crate::{get_request, Accept, Cache, Fetch, Request};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sosie_core::github::media::{key, sources};
use sosie_core::Limits;
use std::collections::{HashMap, HashSet};

pub const MEDIA_HOSTS: [&str; 4] = [
    "https://camo.githubusercontent.com/",
    "https://private-user-images.githubusercontent.com/",
    "https://user-images.githubusercontent.com/",
    "https://github.githubassets.com/",
];
const PLAIN_HOSTS: [&str; 6] = [
    "https://raw.githubusercontent.com/",
    "https://avatars.githubusercontent.com/",
    "https://avatars0.githubusercontent.com/",
    "https://avatars1.githubusercontent.com/",
    "https://avatars2.githubusercontent.com/",
    "https://avatars3.githubusercontent.com/",
];
const GITHUB: &str = "https://github.com/";
const ATTACHMENTS: &str = "https://github.com/user-attachments/assets/";
const ATTACHMENT_FILES: &str = "https://github-production-user-asset-6210df.s3.amazonaws.com/";
pub const MEDIA_REQUESTS: usize = 256;
pub const MEDIA_WAVE: usize = 8;
pub const MEDIA_STOP_BYTES: usize = MAX_INPUT_BYTES / 4 * 3;
const LFS_POINTER: &[u8] = b"version https://git-lfs.github.com/spec/";

pub fn is_media(url: &str) -> bool {
    let mut hosts = MEDIA_HOSTS.iter().chain(&PLAIN_HOSTS);
    hosts.any(|host| url.starts_with(host)) || is_github_image(url) || is_attachment(url)
}

pub fn redirects_to_media(from: &str, to: &str) -> bool {
    !from.starts_with(ATTACHMENT_FILES)
        && (is_media(to) || is_attachment(from) && to.starts_with(ATTACHMENT_FILES))
}

fn is_attachment(url: &str) -> bool {
    url.strip_prefix(ATTACHMENTS).is_some_and(|id| {
        id.split('-').map(str::len).eq([8, 4, 4, 4, 12])
            && id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
    })
}

fn is_github_image(url: &str) -> bool {
    let whole = |segment: &String| {
        !matches!(segment.as_str(), "" | "." | "..")
            && !segment.contains(['/', '\\'])
            && !segment.contains(char::is_control)
            && percent_decoded(segment).is_none_or(|again| again == *segment)
    };
    let Some(parts) = segments(url).filter(|_| url.starts_with(GITHUB)) else {
        return false;
    };
    let parts: Vec<&str> = match parts.iter().all(whole) {
        true => parts.iter().map(String::as_str).collect(),
        false => return false,
    };
    match parts.as_slice() {
        [owner, name, "raw", _, _, ..]
        | [owner, name, "workflows", _, "badge.svg"]
        | [owner, name, "actions", "workflows", _, "badge.svg"] => Repo::new(owner, name).is_some(),
        _ => false,
    }
}

fn host_names() -> impl Iterator<Item = &'static str> {
    MEDIA_HOSTS.iter().map(|h| h.trim_start_matches("https://"))
}

pub fn redact(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let plain = PLAIN_HOSTS.iter().chain([&GITHUB, &ATTACHMENT_FILES]);
    let plain = plain.map(|h| h.trim_start_matches("https://"));
    if host_names().chain(plain).any(|h| rest.starts_with(h)) {
        url.split(['?', '#']).next().unwrap_or(url)
    } else {
        url
    }
}

pub fn redact_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut starts: Vec<usize> = host_names()
        .flat_map(|host| html.match_indices(host))
        .map(|(start, _)| start)
        .collect();
    starts.sort_unstable();
    let mut at = 0;
    for start in starts {
        let Some(head) = html.get(at..start) else {
            continue;
        };
        out.push_str(head);
        let tail = &html[start..];
        let end = tail
            .find(|c: char| matches!(c, '"' | '\'' | '<' | '>' | '\\') || c.is_whitespace())
            .unwrap_or(tail.len());
        out.push_str(key(&tail[..end]));
        at = start + end;
    }
    out.push_str(&html[at..]);
    out
}

pub fn redacted(mut resolved: Resolved) -> Resolved {
    for body in resolved.bodies_mut() {
        body.html = redact_html(&body.html);
    }
    resolved
}

pub fn with_media(resolved: Resolved, fetch: &dyn Fetch, cache: &dyn Cache) -> Resolved {
    let urls = addresses(&resolved);
    with_own_media(resolved, urls, &HashMap::new(), fetch, cache, &|_| None)
}

pub(crate) fn addresses(resolved: &Resolved) -> Vec<String> {
    let mut seen = HashSet::new();
    resolved
        .bodies()
        .into_iter()
        .flat_map(|body| sources(body, Limits::default().max_nesting))
        .filter(|url| seen.insert(key(url).to_string()))
        .collect()
}

pub(crate) fn with_own_media(
    resolved: Resolved,
    urls: Vec<String>,
    local: &HashMap<String, Vec<u8>>,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    own: &dyn Fn(&str) -> Option<Request>,
) -> Resolved {
    let limits = Limits::default();
    let mut images: Vec<Option<Image>> = vec![None; urls.len()];
    let mut wanted: Vec<(usize, bool, Request)> = Vec::new();
    for (i, url) in urls.iter().enumerate() {
        if let Some(bytes) = local.get(url) {
            images[i] = Some(match bytes.starts_with(LFS_POINTER) {
                true => Image::Unfetched,
                false => Image::Loaded {
                    bytes: STANDARD.encode(bytes),
                },
            });
            continue;
        }
        let hosted = is_media(url);
        let request = match hosted {
            true => Some(get_request(url.clone(), Accept::Any)),
            false => own(url),
        };
        match (request, cache.get(&cached(url)).filter(|_| hosted)) {
            (None, _) => images[i] = Some(Image::Unfetched),
            (Some(_), Some(bytes)) => {
                images[i] = Some(Image::Loaded {
                    bytes: STANDARD.encode(&bytes),
                });
            }
            (Some(request), None) => wanted.push((i, hosted, request)),
        }
    }
    wanted.truncate(MEDIA_REQUESTS);
    let mut fetched: usize = local.values().map(Vec::len).sum();
    for wave in wanted.chunks(MEDIA_WAVE) {
        if fetched >= MEDIA_STOP_BYTES {
            break;
        }
        let round: Vec<Request> = wave.iter().map(|(_, _, r)| r.clone()).collect();
        for (&(i, hosted, _), answer) in wave.iter().zip(fetch.fetch_all(&round)) {
            images[i] = Some(match answer {
                Ok(r) if r.status == 429 || r.body.starts_with(LFS_POINTER) => Image::Unfetched,
                Ok(r) if r.status >= 400 && is_attachment(&urls[i]) => Image::Unfetched,
                Ok(r)
                    if (200..300).contains(&r.status) && r.body.len() <= limits.max_media_bytes =>
                {
                    fetched += r.body.len();
                    if hosted {
                        cache.put(&cached(&urls[i]), &r.body);
                    }
                    Image::Loaded {
                        bytes: STANDARD.encode(&r.body),
                    }
                }
                Ok(r) if r.status == 404 || (hosted && r.status >= 400) => Image::Broken,
                _ => Image::Unfetched,
            });
        }
    }
    let mut resolved = redacted(resolved);
    let mut free = MAX_INPUT_BYTES.saturating_sub(resolved.to_json().len());
    for (url, image) in urls.iter().zip(images) {
        let first = resolved.images().is_empty();
        let smaller = [image.unwrap_or(Image::Unfetched), Image::Unfetched];
        let kept = smaller.into_iter().find_map(|image| {
            let left = free.checked_sub(image_bytes(key(url), &image, first))?;
            Some((image, left))
        });
        if let Some((image, left)) = kept {
            resolved.images_mut().insert(key(url).to_string(), image);
            free = left;
        }
    }
    resolved
}

fn cached(url: &str) -> String {
    format!("media:{}", key(url))
}
