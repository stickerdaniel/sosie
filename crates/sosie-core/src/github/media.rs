use super::html;
use crate::fonts::Fonts;
use crate::limits::Limits;
use crate::paint::{decode_scaled, render_svg, Bitmap, ImageError, SVG_LOOK_SHARE};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    Loaded(Arc<[u8]>),
    Broken,
}

pub(crate) type Size = (u32, u32);

#[derive(Default)]
struct Decoded {
    result: Option<Result<(), ImageError>>,
    kept: Vec<(Size, Arc<Bitmap>)>,
    drawings: Vec<Drawn>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub size: (f32, f32),
    pub target: Size,
    pub limits: Limits,
    pub work: u64,
}

#[derive(Default)]
pub(crate) struct Drawing {
    pub bitmap: Option<Arc<Bitmap>>,
    pub missing: BTreeSet<&'static str>,
    pub spent: u64,
}

struct Drawn {
    fonts: Arc<()>,
    place: Place,
    bitmap: Weak<Bitmap>,
    missing: BTreeSet<&'static str>,
    spent: u64,
}

impl Drawn {
    fn again(&self, fonts: &Fonts, place: &Place) -> Option<Drawing> {
        let work = self.place.work;
        let ample = |work: u64| work / SVG_LOOK_SHARE > self.spent;
        let same = Arc::ptr_eq(&self.fonts, fonts.state())
            && self.place == Place { work, ..*place }
            && (work == place.work || ample(work) && ample(place.work));
        let bitmap = same.then(|| self.bitmap.upgrade())??;
        Some(Drawing {
            bitmap: Some(bitmap),
            missing: self.missing.clone(),
            spent: self.spent,
        })
    }
}

#[derive(Clone, Default)]
struct Pixels(Arc<Mutex<BTreeMap<String, Decoded>>>);

impl fmt::Debug for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Pixels")
    }
}

impl PartialEq for Pixels {
    fn eq(&self, _: &Pixels) -> bool {
        true
    }
}

impl Eq for Pixels {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    images: Arc<BTreeMap<String, Fetched>>,
    pixels: Pixels,
}

impl Media {
    pub fn new(entries: impl IntoIterator<Item = (String, Fetched)>) -> Media {
        let images = entries
            .into_iter()
            .map(|(url, fetched)| (key(&url).to_string(), fetched))
            .collect();
        Media {
            images: Arc::new(images),
            pixels: Pixels::default(),
        }
    }

    pub fn get(&self, url: &str) -> Option<&Fetched> {
        self.images.get(key(url))
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    fn pixels(&self) -> MutexGuard<'_, BTreeMap<String, Decoded>> {
        self.pixels.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn check(
        &self,
        url: &str,
        level: Size,
        size: Size,
        limits: &Limits,
    ) -> Result<(), ImageError> {
        let known = self.pixels().get(key(url)).and_then(|d| d.result.clone());
        known.unwrap_or_else(|| self.raster(url, level, size, limits).map(drop))
    }

    pub(crate) fn raster(
        &self,
        url: &str,
        level: Size,
        size: Size,
        limits: &Limits,
    ) -> Result<Arc<Bitmap>, ImageError> {
        let mut pixels = self.pixels();
        let decoded = pixels.entry(key(url).to_string()).or_default();
        let same = |(l, b): &&(Size, Arc<Bitmap>)| *l == level && b.upright_size() == size;
        if let Some((_, bitmap)) = decoded.kept.iter().find(same) {
            return Ok(bitmap.clone());
        }
        let Some(Fetched::Loaded(bytes)) = self.get(url) else {
            return Err(ImageError::Unsupported);
        };
        let bitmap = decode_scaled(bytes, level, size, limits);
        decoded.result = Some(bitmap.as_ref().map(drop).map_err(ImageError::clone));
        let bitmap = Arc::new(bitmap?);
        decoded.kept.retain(|(_, b)| Arc::strong_count(b) > 1);
        decoded.kept.push((level, bitmap.clone()));
        Ok(bitmap)
    }

    pub(crate) fn vector(&self, url: &str, fonts: &Fonts, place: Place) -> Drawing {
        let Some(Fetched::Loaded(bytes)) = self.get(url) else {
            return Drawing::default();
        };
        let mut pixels = self.pixels();
        let drawings = &mut pixels.entry(key(url).to_string()).or_default().drawings;
        if let Some(known) = drawings.iter().find_map(|drawn| drawn.again(fonts, &place)) {
            return known;
        }
        drawings.retain(|drawn| drawn.bitmap.strong_count() > 0);
        let mut left = place.work;
        let mut missing = BTreeSet::new();
        let bitmap = render_svg(
            fonts,
            bytes,
            place.size,
            place.target,
            &place.limits,
            &mut left,
            &mut missing,
        );
        let bitmap = bitmap.ok().map(Arc::new);
        let spent = place.work - left;
        if let Some(bitmap) = &bitmap {
            drawings.push(Drawn {
                fonts: fonts.state().clone(),
                place,
                bitmap: Arc::downgrade(bitmap),
                missing: missing.clone(),
                spent,
            });
        }
        Drawing {
            bitmap,
            missing,
            spent,
        }
    }
}

const AVATARS: [&str; 5] = [
    "https://avatars.githubusercontent.com/",
    "https://avatars0.githubusercontent.com/",
    "https://avatars1.githubusercontent.com/",
    "https://avatars2.githubusercontent.com/",
    "https://avatars3.githubusercontent.com/",
];

pub fn key(url: &str) -> &str {
    let whole = url.split('#').next().unwrap_or(url);
    let path = whole.split('?').next().unwrap_or(whole);
    let badge = path.starts_with("https://github.com/") && path.ends_with("/badge.svg");
    if badge || AVATARS.iter().any(|host| path.starts_with(host)) {
        whole
    } else {
        path
    }
}

pub fn sources(body_html: &str, max_depth: usize) -> Vec<String> {
    let Ok(tree) = html::parse(body_html, max_depth) else {
        return Vec::new();
    };
    shown(&tree).map(str::to_string).collect()
}

fn shown(tree: &html::Tree) -> impl Iterator<Item = &str> {
    tree.elements()
        .filter(|&id| !hidden(tree, id))
        .filter_map(|id| match tree.name(id) {
            Some("img") => tree.attr(id, "src"),
            Some("source") => tree
                .attr(id, "srcset")
                .and_then(|s| s.split_ascii_whitespace().next()),
            _ => None,
        })
}

pub(super) fn uses(tree: &html::Tree) -> HashMap<String, usize> {
    let mut uses = HashMap::new();
    for url in shown(tree) {
        *uses.entry(key(url).to_string()).or_default() += 1;
    }
    uses
}

pub(super) fn hidden(tree: &html::Tree, id: html::NodeId) -> bool {
    let mut child = id;
    while let Some(parent) = tree.parent(child) {
        if tree.name(parent) == Some("details")
            && tree.attr(parent, "open").is_none()
            && tree.summary(parent) != Some(child)
        {
            return true;
        }
        child = parent;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_url_finds_its_bytes_without_the_token() {
        let media = Media::new([(
            "https://private-user-images.githubusercontent.com/1/a.png?jwt=old".to_string(),
            Fetched::Broken,
        )]);
        assert_eq!(
            media.get("https://private-user-images.githubusercontent.com/1/a.png?jwt=new"),
            Some(&Fetched::Broken)
        );
        assert_eq!(
            media.get("https://camo.githubusercontent.com/1/a.png"),
            None
        );
    }

    #[test]
    fn a_badge_and_an_avatar_keep_the_query_and_no_other_image_does() {
        let badge = "https://github.com/o/r/actions/workflows/a.yml/badge.svg";
        for (url, kept) in [
            (format!("{badge}?branch=dev&event=push"), true),
            (format!("{badge}?branch=dev&style=plastic"), true),
            (
                "https://avatars.githubusercontent.com/u/1?v=4&s=40".into(),
                true,
            ),
            (
                "https://avatars.githubusercontent.com/?size=40&u=1".into(),
                true,
            ),
            (
                "https://avatars0.githubusercontent.com/u/1?s=40".into(),
                true,
            ),
            (
                "https://avatars1.githubusercontent.com/u/1?s=40".into(),
                true,
            ),
            (
                "https://avatars2.githubusercontent.com/u/1?s=40".into(),
                true,
            ),
            (
                "https://avatars3.githubusercontent.com/u/1?s=40".into(),
                true,
            ),
            (
                "https://github.com/o/r/raw/main/a.png?branch=dev".into(),
                false,
            ),
            (
                "https://raw.githubusercontent.com/o/r/main/badge.svg?a=1".into(),
                false,
            ),
            (
                "https://private-user-images.githubusercontent.com/1/2.png?jwt=T".into(),
                false,
            ),
        ] {
            let (path, _) = url.split_once('?').unwrap();
            assert_eq!(key(&url), if kept { &url } else { path });
            assert_eq!(key(&format!("{url}#a?s=1")), key(&url));
        }
    }

    #[test]
    fn sources_lists_every_image_and_picture_source_in_body_order() {
        let html = r#"<p><img src="https://a/1.png"></p><themed-picture><picture><source media="(prefers-color-scheme: dark)" srcset="https://a/2.png 2x"><img src="https://a/3.png"></picture></themed-picture>"#;
        assert_eq!(
            sources(html, 64),
            ["https://a/1.png", "https://a/2.png", "https://a/3.png"]
        );
    }

    #[test]
    fn sources_skips_images_a_closed_panel_hides() {
        let html = r#"<details><summary><img src="https://a/1.png"></summary><p><img src="https://a/2.png"></p><details open><summary>s</summary><img src="https://a/3.png"></details></details><details open><summary>s</summary><p><img src="https://a/4.png"></p></details>"#;
        assert_eq!(sources(html, 64), ["https://a/1.png", "https://a/4.png"]);
    }
}
