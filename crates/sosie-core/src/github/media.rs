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

pub fn key(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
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

fn hidden(tree: &html::Tree, id: html::NodeId) -> bool {
    let mut child = id;
    while let Some(parent) = tree.parent(child) {
        if tree.name(parent) == Some("details") && tree.attr(parent, "open").is_none() {
            let summary = tree
                .children(parent)
                .iter()
                .copied()
                .find(|&k| tree.name(k) == Some("summary"));
            if summary != Some(child) {
                return true;
            }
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
