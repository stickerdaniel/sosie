use crate::model::{Image, Resolved, MAX_INPUT_BYTES};
use crate::{Accept, Cache, Fetch, Method, Request};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sosie_core::github::media::{key, sources};
use sosie_core::Limits;

pub const MEDIA_HOSTS: [&str; 4] = [
    "https://camo.githubusercontent.com/",
    "https://private-user-images.githubusercontent.com/",
    "https://user-images.githubusercontent.com/",
    "https://github.githubassets.com/",
];
pub const MEDIA_REQUESTS: usize = 20;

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
    let mut rest = html;
    while let Some(start) = host_names().filter_map(|h| rest.find(h)).min() {
        let (head, tail) = rest.split_at(start);
        out.push_str(head);
        let end = tail
            .find(|c: char| matches!(c, '"' | '\'' | '<' | '>' | '\\') || c.is_whitespace())
            .unwrap_or(tail.len());
        out.push_str(key(&tail[..end]));
        rest = &tail[end..];
    }
    out.push_str(rest);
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
    let mut urls: Vec<String> = Vec::new();
    for body in resolved.bodies() {
        for url in sources(body, limits.max_nesting) {
            if !urls.iter().any(|u| key(u) == key(&url)) {
                urls.push(url);
            }
        }
    }
    let mut resolved = redacted(resolved);
    let mut requests = 0;
    for url in urls {
        let image = if !is_media(&url) || requests == MEDIA_REQUESTS {
            Image::Unfetched
        } else {
            let cached = format!("media:{}", key(&url));
            match cache.get(&cached) {
                Some(bytes) => Image::Loaded {
                    bytes: STANDARD.encode(&bytes),
                },
                None => {
                    requests += 1;
                    load(fetch, cache, &url, &cached, &limits)
                }
            }
        };
        admit(&mut resolved, key(&url).to_string(), image);
    }
    resolved
}

fn load(fetch: &dyn Fetch, cache: &dyn Cache, url: &str, cached: &str, limits: &Limits) -> Image {
    let request = Request {
        method: Method::Get,
        url: url.to_string(),
        body: None,
        accept: Accept::Any,
    };
    match fetch.fetch(&request) {
        Ok(r) if (200..300).contains(&r.status) && r.body.len() <= limits.max_media_bytes => {
            cache.put(cached, &r.body);
            Image::Loaded {
                bytes: STANDARD.encode(&r.body),
            }
        }
        Ok(r) if r.status >= 400 => Image::Broken,
        _ => Image::Unfetched,
    }
}

fn admit(resolved: &mut Resolved, key: String, image: Image) {
    let fallback = match image {
        Image::Loaded { .. } => Some(Image::Unfetched),
        _ => None,
    };
    for image in std::iter::once(image).chain(fallback) {
        resolved.images_mut().insert(key.clone(), image);
        if resolved.to_json().len() <= MAX_INPUT_BYTES {
            return;
        }
    }
    resolved.images_mut().remove(&key);
}
