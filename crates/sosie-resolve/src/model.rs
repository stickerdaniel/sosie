use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{Reaction, WarningCode};
use std::collections::BTreeMap;
use std::fmt;

pub const MAX_INPUT_BYTES: usize = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    MarkdownEndpoint,
    Posted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageKind {
    Issue,
    Pull,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BodyPage {
    Issue,
    Pull,
    File,
}

impl From<PageKind> for BodyPage {
    fn from(page: PageKind) -> BodyPage {
        match page {
            PageKind::Issue => BodyPage::Issue,
            PageKind::Pull => BodyPage::Pull,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Html {
    pub html: String,
    pub origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    #[serde(with = "code")]
    pub code: WarningCode,
    pub element: String,
}

mod code {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};
    use sosie_core::github::WarningCode;

    pub fn serialize<S: Serializer>(code: &WarningCode, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(code.as_str())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<WarningCode, D::Error> {
        let text = String::deserialize(d)?;
        WarningCode::parse(&text)
            .ok_or_else(|| D::Error::custom(format!("unknown warning code {text:?}")))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reactions(pub sosie_core::github::Reactions);

impl Reactions {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn from_rest(item: &Value) -> Reactions {
        let rollup = &item["reactions"];
        Reactions(
            Reaction::ALL
                .into_iter()
                .fold(sosie_core::github::Reactions::NONE, |out, r| {
                    let count = rollup[r.key()].as_u64().unwrap_or(0);
                    out.with(r, u32::try_from(count).unwrap_or(u32::MAX))
                }),
        )
    }
}

impl Serialize for Reactions {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(
            Reaction::ALL
                .into_iter()
                .map(|r| (r.key(), self.0.count(r)))
                .filter(|&(_, c)| c > 0),
        )
    }
}

impl<'de> Deserialize<'de> for Reactions {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let map = BTreeMap::<String, u32>::deserialize(d)?;
        map.into_iter()
            .try_fold(Reactions::default(), |out, (key, count)| {
                let r = Reaction::ALL
                    .into_iter()
                    .find(|r| r.key() == key)
                    .ok_or_else(|| D::Error::custom(format!("unknown reaction {key:?}")))?;
                Ok(Reactions(out.0.with(r, count)))
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    pub calls: u32,
    pub ms: u64,
    pub context: String,
    pub origin: Origin,
    #[serde(default)]
    pub warnings: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub login: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default)]
    pub badges: Vec<String>,
}

impl Author {
    pub fn avatar_bytes(&self) -> Result<Option<Vec<u8>>, ModelError> {
        self.avatar
            .as_deref()
            .map(|a| {
                STANDARD
                    .decode(a)
                    .map_err(|e| ModelError::Invalid(format!("author.avatar: {e}")))
            })
            .transpose()
    }

    pub fn encode_avatar(bytes: &[u8]) -> String {
        STANDARD.encode(bytes)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Image {
    Loaded { bytes: String },
    Broken,
    Unfetched,
}

pub type Images = BTreeMap<String, Image>;

pub fn media(images: &Images) -> Result<Media, ModelError> {
    let mut out = Vec::new();
    for (url, image) in images {
        let fetched = match image {
            Image::Loaded { bytes } => Fetched::Loaded(
                STANDARD
                    .decode(bytes)
                    .map_err(|e| ModelError::Invalid(format!("media: {e}")))?
                    .into(),
            ),
            Image::Broken => Fetched::Broken,
            Image::Unfetched => continue,
        };
        out.push((url.clone(), fetched));
    }
    Ok(Media::new(out))
}

const EMPTY: Image = Image::Loaded {
    bytes: String::new(),
};

pub(crate) fn image_bytes(key: &str, image: &Image, first: bool) -> usize {
    let (bytes, image) = match image {
        Image::Loaded { bytes } => (bytes.len(), EMPTY),
        Image::Broken | Image::Unfetched => (0, image.clone()),
    };
    let object = BTreeMap::from([("media", BTreeMap::from([(key, image)]))]);
    let alone = serde_json::to_string_pretty(&object)
        .unwrap_or_else(|_| unreachable!("a JSON value serializes"));
    let entry = alone.len() - "{\n  \"media\": {\n  }\n}".len() + bytes;
    let around = if first { ",\n  \"media\": {\n  }" } else { "," };
    entry + around.len()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkdownSurface {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<BodyPage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<String>,
    pub body: Html,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve: Option<Cost>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media: Images,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommentSurface {
    pub page: PageKind,
    pub author: Author,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub now: String,
    pub body: Html,
    #[serde(default, skip_serializing_if = "Reactions::is_empty")]
    pub reactions: Reactions,
    #[serde(default, skip_serializing_if = "is_false")]
    pub edited: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub linked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve: Option<Cost>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media: Images,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RowKind {
    Context,
    Addition,
    Deletion,
    Hunk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Event {
    Comment,
    Approve,
    RequestChanges,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiffRow {
    pub kind: RowKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<u32>,
    pub html: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuggestionRow {
    pub kind: RowKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    pub html: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub start: Side,
    pub end: Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThreadLabel {
    Outdated,
    Resolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub author: Author,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub body: Html,
    #[serde(default, skip_serializing_if = "Reactions::is_empty")]
    pub reactions: Reactions,
    #[serde(default, skip_serializing_if = "is_false")]
    pub edited: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thread {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<ThreadLabel>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
    #[serde(default)]
    pub rows: Vec<DiffRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
    pub body: Html,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<Vec<SuggestionRow>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
    #[serde(default, skip_serializing_if = "Reactions::is_empty")]
    pub reactions: Reactions,
    #[serde(default, skip_serializing_if = "is_false")]
    pub edited: bool,
}

impl Thread {
    pub fn bodies(&self) -> impl Iterator<Item = &Html> {
        std::iter::once(&self.body).chain(self.replies.iter().map(|r| &r.body))
    }

    fn bodies_mut(&mut self) -> impl Iterator<Item = &mut Html> {
        std::iter::once(&mut self.body).chain(self.replies.iter_mut().map(|r| &mut r.body))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewSurface {
    pub event: Event,
    pub author: Author,
    #[serde(rename = "reviewerIsAuthor")]
    pub reviewer_is_author: bool,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub now: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Html>,
    #[serde(default, skip_serializing_if = "Reactions::is_empty")]
    pub reactions: Reactions,
    #[serde(default, skip_serializing_if = "is_false")]
    pub edited: bool,
    pub threads: Vec<Thread>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub linked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve: Option<Cost>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media: Images,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewCommentSurface {
    pub author: Author,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub now: String,
    pub thread: Thread,
    #[serde(default, skip_serializing_if = "is_false")]
    pub linked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve: Option<Cost>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media: Images,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    Markdown(MarkdownSurface),
    Comment(CommentSurface),
    Review(ReviewSurface),
    ReviewComment(ReviewCommentSurface),
}

pub const KINDS: [&str; 4] = ["markdown", "comment", "review", "review-comment"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    TooLarge { bytes: usize, max: usize },
    Syntax(String),
    UnknownKind(String),
    UnknownField(String),
    Invalid(String),
}

impl ModelError {
    pub fn code(&self) -> &'static str {
        match self {
            ModelError::TooLarge { .. } => "input-too-large",
            ModelError::Syntax(_) => "json-syntax",
            ModelError::UnknownKind(_) => "unknown-kind",
            ModelError::UnknownField(_) => "unknown-field",
            ModelError::Invalid(_) => "invalid-input",
        }
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.code();
        match self {
            ModelError::TooLarge { bytes, max } => {
                write!(f, "{code}: {bytes} bytes exceed {max} bytes")
            }
            ModelError::Syntax(why) | ModelError::UnknownField(why) | ModelError::Invalid(why) => {
                write!(f, "{code}: {why}")
            }
            ModelError::UnknownKind(kind) => write!(
                f,
                "{code}: kind {kind:?} is not one of {}",
                KINDS.map(|k| format!("{k:?}")).join(", ")
            ),
        }
    }
}

impl std::error::Error for ModelError {}

pub(crate) fn object(bytes: &[u8], max: usize) -> Result<Map<String, Value>, ModelError> {
    if bytes.len() > max {
        return Err(ModelError::TooLarge {
            bytes: bytes.len(),
            max,
        });
    }
    match serde_json::from_slice(bytes) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(ModelError::Invalid("expected a JSON object".to_string())),
        Err(e) => Err(ModelError::Syntax(e.to_string())),
    }
}

pub(crate) fn strict<T: DeserializeOwned>(map: Map<String, Value>) -> Result<T, ModelError> {
    serde_json::from_value(Value::Object(map)).map_err(|e| {
        let why = e.to_string();
        if why.starts_with("unknown field") {
            ModelError::UnknownField(why)
        } else {
            ModelError::Invalid(why)
        }
    })
}

impl Resolved {
    pub fn parse(bytes: &[u8]) -> Result<Resolved, ModelError> {
        let mut map = object(bytes, MAX_INPUT_BYTES)?;
        let kind = match map.remove("kind") {
            Some(Value::String(k)) => k,
            Some(_) => return Err(ModelError::Invalid("kind must be a string".to_string())),
            None => return Err(ModelError::Invalid("missing field `kind`".to_string())),
        };
        match kind.as_str() {
            "markdown" => strict(map).map(Resolved::Markdown),
            "comment" => strict(map).map(Resolved::Comment),
            "review" => strict(map).map(Resolved::Review),
            "review-comment" => strict(map).map(Resolved::ReviewComment),
            _ => Err(ModelError::UnknownKind(kind)),
        }
    }

    pub fn to_json(&self) -> String {
        let (kind, value) = match self {
            Resolved::Markdown(m) => ("markdown", serde_json::to_value(m)),
            Resolved::Comment(c) => ("comment", serde_json::to_value(c)),
            Resolved::Review(r) => ("review", serde_json::to_value(r)),
            Resolved::ReviewComment(r) => ("review-comment", serde_json::to_value(r)),
        };
        let Ok(Value::Object(fields)) = value else {
            unreachable!("surfaces serialize to objects")
        };
        let mut out = Map::new();
        out.insert("kind".to_string(), Value::String(kind.to_string()));
        out.extend(fields);
        let mut text = serde_json::to_string_pretty(&Value::Object(out))
            .unwrap_or_else(|_| unreachable!("a JSON value serializes"));
        text.push('\n');
        text
    }

    pub fn linked(mut self) -> Resolved {
        match &mut self {
            Resolved::Markdown(_) => {}
            Resolved::Comment(c) => c.linked = true,
            Resolved::Review(r) => r.linked = true,
            Resolved::ReviewComment(r) => r.linked = true,
        }
        self
    }

    pub fn cost(&self) -> Option<&Cost> {
        match self {
            Resolved::Markdown(m) => m.resolve.as_ref(),
            Resolved::Comment(c) => c.resolve.as_ref(),
            Resolved::Review(r) => r.resolve.as_ref(),
            Resolved::ReviewComment(r) => r.resolve.as_ref(),
        }
    }

    pub(crate) fn cost_mut(&mut self) -> Option<&mut Cost> {
        match self {
            Resolved::Markdown(m) => m.resolve.as_mut(),
            Resolved::Comment(c) => c.resolve.as_mut(),
            Resolved::Review(r) => r.resolve.as_mut(),
            Resolved::ReviewComment(r) => r.resolve.as_mut(),
        }
    }

    pub fn images(&self) -> &Images {
        match self {
            Resolved::Markdown(m) => &m.media,
            Resolved::Comment(c) => &c.media,
            Resolved::Review(r) => &r.media,
            Resolved::ReviewComment(r) => &r.media,
        }
    }

    pub fn images_mut(&mut self) -> &mut Images {
        match self {
            Resolved::Markdown(m) => &mut m.media,
            Resolved::Comment(c) => &mut c.media,
            Resolved::Review(r) => &mut r.media,
            Resolved::ReviewComment(r) => &mut r.media,
        }
    }

    pub fn bodies_mut(&mut self) -> Vec<&mut Html> {
        match self {
            Resolved::Markdown(m) => vec![&mut m.body],
            Resolved::Comment(c) => vec![&mut c.body],
            Resolved::Review(r) => r
                .body
                .iter_mut()
                .chain(r.threads.iter_mut().flat_map(Thread::bodies_mut))
                .collect(),
            Resolved::ReviewComment(r) => r.thread.bodies_mut().collect(),
        }
    }

    pub(crate) fn titled_bodies_mut(&mut self) -> Vec<&mut Html> {
        match self {
            Resolved::Review(r) => r.threads.iter_mut().flat_map(Thread::bodies_mut).collect(),
            _ => self.bodies_mut(),
        }
    }

    pub fn bodies(&self) -> Vec<&str> {
        match self {
            Resolved::Markdown(m) => vec![m.body.html.as_str()],
            Resolved::Comment(c) => vec![c.body.html.as_str()],
            Resolved::Review(r) => r
                .body
                .iter()
                .chain(r.threads.iter().flat_map(Thread::bodies))
                .map(|b| b.html.as_str())
                .collect(),
            Resolved::ReviewComment(r) => r.thread.bodies().map(|b| b.html.as_str()).collect(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Resolved::Markdown(_) => KINDS[0],
            Resolved::Comment(_) => KINDS[1],
            Resolved::Review(_) => KINDS[2],
            Resolved::ReviewComment(_) => KINDS[3],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMENT: &str = r#"{
      "kind": "comment",
      "page": "issue",
      "author": { "login": "octo", "avatar": "iVBORw0K", "badges": ["Owner"] },
      "createdAt": "2026-12-01T19:57:33Z",
      "now": "2026-12-02T00:00:00Z",
      "body": { "html": "<p>Hi</p>", "origin": "posted" }
    }"#;

    #[test]
    fn a_comment_round_trips_through_json() {
        let parsed = Resolved::parse(COMMENT.as_bytes()).unwrap();
        let Resolved::Comment(c) = &parsed else {
            panic!("comment expected")
        };
        assert_eq!(c.author.avatar_bytes().unwrap().unwrap(), b"\x89PNG\r\n");
        assert_eq!(
            Resolved::parse(parsed.to_json().as_bytes()).unwrap(),
            parsed
        );
    }

    #[test]
    fn unknown_fields_kinds_and_sizes_fail_with_their_codes() {
        let extra = COMMENT.replace("\"now\"", "\"subject_type\": \"line\", \"now\"");
        let nested = COMMENT.replace("\"origin\": \"posted\"", "\"origin\": \"posted\", \"x\": 1");
        let kind = COMMENT.replace("\"comment\"", "\"readme\"");
        for (input, code) in [
            (extra.as_str(), "unknown-field"),
            (nested.as_str(), "unknown-field"),
            (kind.as_str(), "unknown-kind"),
            ("{", "json-syntax"),
            ("[]", "invalid-input"),
        ] {
            assert_eq!(
                Resolved::parse(input.as_bytes()).unwrap_err().code(),
                code,
                "{input}"
            );
        }
        let big = vec![b' '; MAX_INPUT_BYTES + 1];
        assert_eq!(Resolved::parse(&big).unwrap_err().code(), "input-too-large");
    }
}
