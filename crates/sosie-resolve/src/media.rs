use crate::model::{image_bytes, Image, Resolved, MAX_INPUT_BYTES};
use crate::{Accept, Cache, Fetch, Method, Request};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sosie_core::github::media::{key, sources};
use sosie_core::Limits;
use std::collections::HashSet;

pub const MEDIA_HOSTS: [&str; 4] = [
    "https://camo.githubusercontent.com/",
    "https://private-user-images.githubusercontent.com/",
    "https://user-images.githubusercontent.com/",
    "https://github.githubassets.com/",
];
pub const MEDIA_REQUESTS: usize = 256;
pub const MEDIA_WAVE: usize = 8;
pub const MEDIA_STOP_BYTES: usize = MAX_INPUT_BYTES / 4 * 3;

pub fn is_media(url: &str) -> bool {
    MEDIA_HOSTS.iter().any(|host| url.starts_with(host))
}

fn host_names() -> impl Iterator<Item = &'static str> {
    MEDIA_HOSTS.iter().map(|h| h.trim_start_matches("https://"))
}

pub fn redact(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    if host_names().any(|h| rest.starts_with(h)) {
        key(url)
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
    let limits = Limits::default();
    let mut seen = HashSet::new();
    let urls: Vec<String> = resolved
        .bodies()
        .into_iter()
        .flat_map(|body| sources(body, limits.max_nesting))
        .filter(|url| seen.insert(key(url).to_string()))
        .collect();
    let mut images: Vec<Option<Image>> = urls
        .iter()
        .map(|url| match cache.get(&cached(url)) {
            _ if !is_media(url) => Some(Image::Unfetched),
            Some(bytes) => Some(Image::Loaded {
                bytes: STANDARD.encode(&bytes),
            }),
            None => None,
        })
        .collect();
    let wanted: Vec<usize> = (0..urls.len())
        .filter(|&i| images[i].is_none())
        .take(MEDIA_REQUESTS)
        .collect();
    let mut fetched = 0;
    for wave in wanted.chunks(MEDIA_WAVE) {
        if fetched >= MEDIA_STOP_BYTES {
            break;
        }
        let requests: Vec<Request> = wave
            .iter()
            .map(|&i| Request {
                method: Method::Get,
                url: urls[i].clone(),
                body: None,
                accept: Accept::Any,
            })
            .collect();
        for (&i, answer) in wave.iter().zip(fetch.fetch_all(&requests)) {
            images[i] = Some(match answer {
                Ok(r)
                    if (200..300).contains(&r.status) && r.body.len() <= limits.max_media_bytes =>
                {
                    fetched += r.body.len();
                    cache.put(&cached(&urls[i]), &r.body);
                    Image::Loaded {
                        bytes: STANDARD.encode(&r.body),
                    }
                }
                Ok(r) if r.status >= 400 => Image::Broken,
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
