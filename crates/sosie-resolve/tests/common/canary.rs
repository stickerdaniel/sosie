use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use sosie_core::github::Instant;
use sosie_resolve::model::ReviewCommentSurface;
use sosie_resolve::{Accept, Clock, Fetch, FetchError, Method, Rate, Request, Resolved, Response};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

pub const API: &str = "https://api.github.com";
pub const CANARY: &str = "stickerdaniel/sosie-canary";
pub const AVATAR: &str = "https://avatars.githubusercontent.com/u/63877413?v=4&size=48";
pub const COPILOT_AVATAR: &str = "https://avatars.githubusercontent.com/in/946600?v=4&size=48";
pub const REVIEW_AVATAR: &str = "https://avatars.githubusercontent.com/u/63877413?u=2e7697d3e83360e057d55dab2eef43cbd7b0cc15&v=4&size=48";
pub const AVATAR_FILE: &str =
    "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";
pub const DEPTH: usize = 128;
pub const CAP: usize = 10;
pub const REVIEW_CAP: usize = 30;
pub const CANARY_REVIEWS: [u64; 5] = [6147756268, 6147757898, 6147764557, 6147768842, 6151527002];
pub const MIXED: u64 = 6184509965;
pub const TASK_REVIEW: u64 = 6199623565;
pub const SYNTHETIC: u64 = 6100000001;

pub struct Corpus {
    pub dir: &'static str,
    pub pull: u64,
    pub answers: &'static str,
    pub clock: &'static str,
}

pub const PULL_14: Corpus = Corpus {
    dir: "review",
    pull: 14,
    answers: "links",
    clock: "2026-12-02T12:00:00Z",
};

pub const PULL_18: Corpus = Corpus {
    dir: "review-tasks",
    pull: 18,
    answers: "review-tasks/api",
    clock: "2026-12-06T12:00:00Z",
};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/github")
}

pub fn read(name: &str) -> Vec<u8> {
    let path = root().join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn json_file(name: &str) -> Value {
    serde_json::from_slice(&read(name)).unwrap()
}

pub struct Fixture {
    pub corpus: &'static Corpus,
    pub key: String,
    pub spec: Value,
    pub comment: Value,
    pub markdown: String,
    pub review: Option<(String, u64)>,
    pub reason: Option<String>,
}

pub fn fixtures() -> Vec<Fixture> {
    fixtures_of(&PULL_14)
}

pub fn fixtures_of(corpus: &'static Corpus) -> Vec<Fixture> {
    let mut out: Vec<Fixture> = std::fs::read_dir(root().join(corpus.dir))
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            let v = name
                .strip_suffix(".json")
                .filter(|n| *n != "pull")
                .map(|_| json_file(&format!("{}/{name}", corpus.dir)))?;
            let comment = v.get("comment").filter(|c| c.is_object())?.clone();
            Some(Fixture {
                corpus,
                key: v["key"].as_str()?.to_string(),
                spec: v["spec"].clone(),
                markdown: v["markdownHtml"].as_str()?.to_string(),
                review: v["review"]["key"]
                    .as_str()
                    .zip(v["review"]["id"].as_u64())
                    .map(|(k, id)| (k.to_string(), id)),
                reason: v["reason"].as_str().map(str::to_string),
                comment,
            })
        })
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Spans {
    Always,
    LostOnce,
    Lost,
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn keyword(line: &str) -> String {
    let start = line.find(|c: char| c.is_ascii_alphabetic());
    let Some(start) = start else {
        return escape(line);
    };
    let end = line[start..]
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map_or(line.len(), |e| start + e);
    format!(
        "{}<span class=\"pl-k\">{}</span>{}",
        escape(&line[..start]),
        escape(&line[start..end]),
        escape(&line[end..])
    )
}

pub fn recorded_highlight(corpus: &Corpus) -> HashMap<String, String> {
    let Ok(bytes) = std::fs::read(root().join(corpus.dir).join("api/highlight.json")) else {
        return HashMap::new();
    };
    let blocks: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
    blocks
        .into_iter()
        .map(|b| {
            let field = |k: &str| b[k].as_str().unwrap().to_string();
            (field("markdown"), field("html"))
        })
        .collect()
}

pub fn record_block(markdown: &str) {
    use std::io::Write;
    let Some(path) = std::env::var_os("SOSIE_RECORD_HIGHLIGHT") else {
        return;
    };
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    file.write_all(format!("{}\n", json!({ "markdown": markdown })).as_bytes())
        .unwrap();
}

pub fn highlight(
    text: &str,
    spans: bool,
    recorded: &HashMap<String, String>,
    misses: &Cell<usize>,
) -> String {
    let mut blocks = Vec::new();
    let mut lines = text.split('\n');
    while let Some(line) = lines.next() {
        let ticks = line.len() - line.trim_start_matches('`').len();
        if ticks < 3 {
            continue;
        }
        let info = &line[ticks..];
        let close = "`".repeat(ticks);
        let raw: Vec<&str> = lines.by_ref().take_while(|l| *l != close).collect();
        let markdown = format!("{close}{info}\n{}\n{close}", raw.join("\n"));
        if spans && !markdown.contains("fn sentinel()") {
            if let Some(html) = recorded.get(&markdown) {
                blocks.push(html.clone());
                continue;
            }
            misses.set(misses.get() + 1);
            record_block(&markdown);
        }
        let body: Vec<String> = raw
            .iter()
            .map(|l| if spans { keyword(l) } else { escape(l) })
            .collect();
        blocks.push(format!(
            "<div class=\"highlight highlight-source-{info}\" dir=\"auto\"><pre class=\"notranslate\">{}</pre></div>",
            body.join("\n")
        ));
    }
    blocks.join("\n")
}

pub struct Canary {
    pub corpus: &'static Corpus,
    pub head: String,
    pub base: String,
    pub spans: Spans,
    pub recorded: HashMap<String, String>,
    pub misses: Cell<usize>,
    pub answers: Cell<usize>,
    pub bodies: HashMap<String, String>,
    pub contents: RefCell<HashMap<(String, String), String>>,
    pub comments: RefCell<HashMap<u64, Value>>,
    pub pull: RefCell<Value>,
    pub file_pages: RefCell<Option<Vec<Value>>>,
    pub repos: RefCell<HashMap<String, Value>>,
    pub reviews: RefCell<HashMap<u64, Value>>,
    pub comment_pages: RefCell<Option<Vec<Value>>>,
    pub statuses: RefCell<HashMap<String, (u16, Rate)>>,
    pub rate: Cell<Rate>,
    pub seen: RefCell<Vec<(Method, String, Accept)>>,
    pub threads: RefCell<Option<Value>>,
}

impl Canary {
    pub fn new(spans: Spans) -> Canary {
        Canary::of(&PULL_14, spans)
    }

    pub fn of(corpus: &'static Corpus, spans: Spans) -> Canary {
        let pull = json_file(&format!("{}/pull.json", corpus.dir));
        let n = corpus.pull;
        let bodies = fixtures_of(corpus)
            .into_iter()
            .map(|f| (f.spec["body"].as_str().unwrap().to_string(), f.markdown))
            .collect();
        Canary {
            corpus,
            head: pull["head"].as_str().unwrap().to_string(),
            base: pull["mergeBase"].as_str().unwrap().to_string(),
            spans,
            recorded: recorded_highlight(corpus),
            misses: Cell::new(0),
            answers: Cell::new(0),
            bodies,
            contents: RefCell::new(HashMap::new()),
            comments: RefCell::new(
                serde_json::from_slice::<Vec<Value>>(&read(&format!(
                    "{}/pull-{n}-comments.json",
                    corpus.answers
                )))
                .unwrap()
                .into_iter()
                .map(|c| (c["id"].as_u64().unwrap(), c))
                .collect(),
            ),
            pull: RefCell::new(json_file(&format!("{}/api/pull-{n}.json", corpus.dir))),
            file_pages: RefCell::new(None),
            repos: RefCell::new(HashMap::new()),
            reviews: RefCell::new(HashMap::new()),
            comment_pages: RefCell::new(None),
            statuses: RefCell::new(HashMap::new()),
            rate: Cell::new(Rate::default()),
            seen: RefCell::new(Vec::new()),
            threads: RefCell::new(None),
        }
    }

    pub fn edit_comment(&self, id: u64, edit: impl FnOnce(&mut Value)) {
        edit(self.comments.borrow_mut().get_mut(&id).unwrap());
    }

    pub fn edit_review(&self, id: u64, edit: impl FnOnce(&mut Value)) {
        let mut reviews = self.reviews.borrow_mut();
        let review = reviews
            .entry(id)
            .or_insert_with(|| json_file(&format!("{}/review-{id}.json", self.corpus.answers)));
        edit(review);
    }

    pub fn new_review(&self, id: u64, body: &str) {
        let mut review = json_file("links/review-6151527002.json");
        review["id"] = json!(id);
        review["body"] = json!(body);
        self.reviews.borrow_mut().insert(id, review);
    }

    pub fn add_comments(&self, review: u64, first: u64, count: u64) -> Vec<Value> {
        let base = self.comments.borrow()[&4770141084].clone();
        let added: Vec<Value> = (first..first + count)
            .map(|id| {
                let mut c = base.clone();
                c["id"] = json!(id);
                c["pull_request_review_id"] = json!(review);
                c["body"] = json!(format!("Note {id}."));
                c
            })
            .collect();
        let mut comments = self.comments.borrow_mut();
        for c in &added {
            comments.insert(c["id"].as_u64().unwrap(), c.clone());
        }
        added
    }

    pub fn comment_list(&self, page: usize) -> Value {
        if let Some(pages) = self.comment_pages.borrow().as_ref() {
            return pages.get(page - 1).cloned().unwrap_or_else(|| json!([]));
        }
        let mut all: Vec<Value> = self.comments.borrow().values().cloned().collect();
        all.sort_by_key(|c| c["id"].as_u64());
        json!(all.chunks(100).nth(page - 1).unwrap_or(&[]).to_vec())
    }

    pub fn calls(&self) -> usize {
        self.seen.borrow().len()
    }

    pub fn sent(&self, url: &str) -> bool {
        self.seen.borrow().iter().any(|(_, u, _)| u == url)
    }

    pub fn replace_content(&self, path: &str, sha: &str, text: String) {
        self.contents
            .borrow_mut()
            .insert((path.to_string(), sha.to_string()), text);
    }

    pub fn content(&self, path: &str, sha: &str) -> Vec<u8> {
        if let Some(text) = self
            .contents
            .borrow()
            .get(&(path.to_string(), sha.to_string()))
        {
            return json!({ "encoding": "base64", "content": STANDARD.encode(text) })
                .to_string()
                .into_bytes();
        }
        let side = if sha == self.head { "head" } else { "base" };
        assert!(sha == self.head || sha == self.base, "unknown ref {sha}");
        read(&format!(
            "{}/api/content-{side}-{}.json",
            self.corpus.dir,
            path.replace('/', "_")
        ))
    }
}

impl Fetch for Canary {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.seen
            .borrow_mut()
            .push((request.method, request.url.clone(), request.accept));
        let ok = |body: Vec<u8>| {
            Ok(Response {
                status: 200,
                body,
                rate: self.rate.get(),
            })
        };
        let repo = format!("{API}/repos/{CANARY}");
        let (dir, n) = (self.corpus.dir, self.corpus.pull);
        let url = request.url.as_str();
        if let Some(&(status, rate)) = self.statuses.borrow().get(url) {
            return Ok(Response {
                status,
                body: br#"{"message":"refused"}"#.to_vec(),
                rate,
            });
        }
        if let Some(id) = url
            .strip_prefix(&format!("{API}/repos/"))
            .and_then(|rest| rest.split_once("/reviews/"))
            .filter(|(pull, _)| pull.contains("/pulls/"))
            .and_then(|(_, id)| id.parse::<u64>().ok())
        {
            let answer = self.reviews.borrow().get(&id).cloned().or_else(|| {
                std::fs::read(root().join(format!("{}/review-{id}.json", self.corpus.answers)))
                    .ok()
                    .map(|b| serde_json::from_slice(&b).unwrap())
            });
            return match answer {
                Some(review) => ok(serde_json::to_vec(&review).unwrap()),
                None => Ok(Response {
                    status: 404,
                    body: br#"{"message":"Not Found"}"#.to_vec(),
                    rate: self.rate.get(),
                }),
            };
        }
        if let Some(page) =
            url.strip_prefix(&format!("{repo}/pulls/{n}/comments?per_page=100&page="))
        {
            return ok(serde_json::to_vec(&self.comment_list(page.parse().unwrap())).unwrap());
        }
        if let Some(id) = url
            .strip_prefix(&format!("{API}/repos/"))
            .and_then(|rest| rest.split_once("/pulls/comments/"))
            .and_then(|(_, id)| id.parse::<u64>().ok())
        {
            let comment = self.comments.borrow().get(&id).cloned().unwrap();
            return ok(serde_json::to_vec(&comment).unwrap());
        }
        if let Some(answer) = url
            .strip_prefix(&format!("{API}/repos/"))
            .and_then(|name| self.repos.borrow().get(name).cloned())
        {
            return ok(serde_json::to_vec(&answer).unwrap());
        }
        if let Some(page) = url.strip_prefix(&format!("{repo}/pulls/{n}/files?per_page=100&page="))
        {
            if let Some(pages) = self.file_pages.borrow().as_ref() {
                let page: usize = page.parse().unwrap();
                return ok(serde_json::to_vec(&pages[page - 1]).unwrap());
            }
        }
        if url == format!("{API}/graphql") {
            let sent: Value = serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
            if !sent["query"].as_str().unwrap().contains("reviewThreads") {
                return Err(FetchError {
                    code: "fetch-refused",
                    reason: "POST is outside the allowlist".to_string(),
                });
            }
            return match self.threads.borrow().as_ref() {
                Some(answer) => ok(serde_json::to_vec(answer).unwrap()),
                None => Ok(Response {
                    status: 403,
                    body: br#"{"message":"API rate limit exceeded for 192.0.2.1. (But here's the good news: Authenticated requests get a higher rate limit. Check out the documentation for more details.)","documentation_url":"https://docs.github.com/rest/overview/resources-in-the-rest-api#rate-limiting"}"#.to_vec(),
                    rate: self.rate.get(),
                }),
            };
        }
        if request.method == Method::Post {
            let sent: Value = serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
            let text = sent["text"].as_str().unwrap();
            if text.contains("fn sentinel()") {
                let n = self.answers.get();
                self.answers.set(n + 1);
                let spans = match self.spans {
                    Spans::Always => true,
                    Spans::LostOnce => n % 2 == 1,
                    Spans::Lost => false,
                };
                return ok(highlight(text, spans, &self.recorded, &self.misses).into_bytes());
            }
            let html = self
                .bodies
                .get(text)
                .cloned()
                .unwrap_or_else(|| format!("<p>{}</p>", escape(text)));
            return ok(html.into_bytes());
        }
        if url == format!("{repo}/pulls/{n}") {
            return ok(serde_json::to_vec(&*self.pull.borrow()).unwrap());
        }
        if url == format!("{repo}/pulls/{n}/files?per_page=100&page=1") {
            return ok(read(&format!("{dir}/api/pull-{n}-files.json")));
        }
        if url == format!("{repo}/compare/{}...{}", self.base, self.head) {
            return ok(read(&format!("{dir}/api/compare.json")));
        }
        if url == format!("{API}/users/stickerdaniel") {
            return ok(read("api/user-stickerdaniel.json"));
        }
        if url == format!("{API}/users/copilot-pull-request-reviewer%5Bbot%5D") {
            return ok(read("api/user-copilot.json"));
        }
        if url == AVATAR || url == COPILOT_AVATAR || url == REVIEW_AVATAR {
            return ok(read(AVATAR_FILE));
        }
        if let Some(rest) = url.strip_prefix(&format!("{repo}/contents/")) {
            let (path, sha) = rest.split_once("?ref=").unwrap();
            return ok(self.content(path, sha));
        }
        panic!("no recorded answer for {url}")
    }
}

pub struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Instant {
        Instant::parse(PULL_14.clock).unwrap()
    }

    fn millis(&self) -> u64 {
        0
    }
}

pub struct CorpusClock(pub &'static Corpus);

impl Clock for CorpusClock {
    fn now(&self) -> Instant {
        Instant::parse(self.0.clock).unwrap()
    }

    fn millis(&self) -> u64 {
        0
    }
}

pub fn fixture(key: &str) -> Fixture {
    fixtures().into_iter().find(|f| f.key == key).unwrap()
}

pub fn link_of(id: u64) -> String {
    link_in(&PULL_14, id)
}

pub fn link_in(corpus: &Corpus, id: u64) -> String {
    format!(
        "https://github.com/{CANARY}/pull/{}#discussion_r{id}",
        corpus.pull
    )
}

pub fn comment_id(f: &Fixture) -> u64 {
    f.comment["id"].as_u64().unwrap()
}

pub fn resolved(key: &str) -> ReviewCommentSurface {
    resolved_in(&PULL_14, key)
}

pub fn resolved_in(corpus: &Corpus, key: &str) -> ReviewCommentSurface {
    match Resolved::parse(&read(&format!("{}/resolved/{key}.json", corpus.dir))).unwrap() {
        Resolved::ReviewComment(c) => c,
        other => panic!("not a review comment: {}", other.kind()),
    }
}

pub fn padded(real: usize, total: usize) -> Vec<Value> {
    let mut files: Vec<Value> =
        serde_json::from_slice(&read("review/api/pull-14-files.json")).unwrap();
    assert_eq!(files.len(), real);
    files.extend((real..total).map(|i| {
        json!({ "filename": format!("pad/{i:04}.txt"), "status": "added", "patch": "@@ -0,0 +1 @@\n+pad" })
    }));
    files.chunks(100).map(|c| json!(c)).collect()
}

pub fn review_link(id: u64) -> String {
    review_link_in(&PULL_14, id)
}

pub fn review_link_in(corpus: &Corpus, id: u64) -> String {
    format!(
        "https://github.com/{CANARY}/pull/{}#pullrequestreview-{id}",
        corpus.pull
    )
}
