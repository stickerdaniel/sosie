use super::html;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    Loaded(Arc<[u8]>),
    Broken,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media(Arc<BTreeMap<String, Fetched>>);

impl Media {
    pub fn new(entries: impl IntoIterator<Item = (String, Fetched)>) -> Media {
        Media(Arc::new(
            entries
                .into_iter()
                .map(|(url, fetched)| (key(&url).to_string(), fetched))
                .collect(),
        ))
    }

    pub fn get(&self, url: &str) -> Option<&Fetched> {
        self.0.get(key(url))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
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
    tree.elements()
        .filter(|&id| !hidden(&tree, id))
        .filter_map(|id| match tree.name(id) {
            Some("img") => tree.attr(id, "src"),
            Some("source") => tree
                .attr(id, "srcset")
                .and_then(|s| s.split_ascii_whitespace().next()),
            _ => None,
        })
        .map(str::to_string)
        .collect()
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
