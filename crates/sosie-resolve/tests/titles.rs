use serde_json::{json, Value};
use sosie_core::github::Impact;
use sosie_resolve::model::Html;
use sosie_resolve::{
    resolve_url, Accept, Fetch, FetchError, Method, NoCache, Rate, Request, Resolved, Response,
    Target,
};

mod common;
use common::recorded::*;

const GRAPHQL: &str = "https://api.github.com/graphql";

fn links() -> Vec<Value> {
    let file = common::recorded::json("tests/fixtures/github/reference-titles.json");
    file["links"].as_array().unwrap().clone()
}

fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

fn posted(link: &Value) -> Vec<(Request, Response)> {
    let mut answers = Vec::new();
    for item in ["comment", "issue"] {
        if let Some(url) = link[item]["url"].as_str() {
            answers.push((get(url, Accept::Html), ok(bytes(&link[item]))));
        }
    }
    answers
}

fn titles(link: &Value, answer: Response) -> (Request, Response) {
    let request = Request {
        method: Method::Post,
        url: GRAPHQL.to_string(),
        body: Some(bytes(&json!({ "query": link["query"] }))),
        accept: Accept::Json,
    };
    (request, answer)
}

fn body(resolved: &Resolved) -> &Html {
    match resolved {
        Resolved::Markdown(m) => &m.body,
        Resolved::Comment(c) => &c.body,
        other => panic!("{} has no single body", other.kind()),
    }
}

fn posted_html(link: &Value) -> &str {
    let item = if link["comment"].is_null() {
        "issue"
    } else {
        "comment"
    };
    link[item]["body_html"].as_str().unwrap()
}

fn unknown(resolved: &Resolved) -> Vec<&str> {
    let cost = resolved.cost().unwrap();
    cost.warnings
        .iter()
        .inspect(|w| {
            assert_eq!(w.code.as_str(), "reference-title-unknown");
            assert_eq!(w.code.impact(), Impact::Loss);
        })
        .map(|w| w.element.as_str())
        .collect()
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let start = text
        .find(from)
        .unwrap_or_else(|| panic!("{from} in {text}"))
        + from.len();
    let end = text[start..].find(to).unwrap_or(text.len() - start);
    &text[start..start + end]
}

#[test]
fn list_references_take_the_icon_title_and_number_of_their_github_page() {
    let mut checked = 0;
    for recorded in links() {
        let url = recorded["url"].as_str().unwrap();
        let mut answers = posted(&recorded);
        let calls = answers.len() + 1;
        answers.push(titles(&recorded, ok(bytes(&recorded["answer"]))));
        let fetch = Recorded::new(answers);
        let resolved = link(url, &fetch).unwrap_or_else(|e| panic!("{url}: {e}"));
        assert_eq!(unknown(&resolved), Vec::<&str>::new(), "{url}");
        assert_eq!(resolved.cost().unwrap().calls as usize, calls, "{url}");
        let page = recorded["page"].as_array().unwrap();
        let drawn: Vec<&str> = body(&resolved)
            .html
            .split("<span class=\"reference\">")
            .skip(1)
            .collect();
        assert_eq!(drawn.len(), page.len(), "{url}");
        for (ours, github) in drawn.iter().zip(page) {
            let icon = between(ours, "<svg ", "</svg>");
            let paths: Vec<&str> = icon
                .split(" d=\"")
                .skip(1)
                .map(|d| d.split('"').next().unwrap())
                .collect();
            let anchor = between(ours, "<a ", "</a></span>");
            let title = between(anchor, ">", "<span class=\"issue-shorthand\">");
            let number = between(anchor, "<span class=\"issue-shorthand\">", "</span>");
            assert_eq!(
                json!({
                    "href": between(anchor, "href=\"", "\""),
                    "icon": between(icon, "class=\"", "\""),
                    "paths": paths,
                    "title": title,
                    "number": number.replace("&nbsp;", "\u{a0}"),
                }),
                *github,
                "{url}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 17);
}

struct TimesOut(Recorded);

impl Fetch for TimesOut {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        if request.url == GRAPHQL {
            return Err(FetchError {
                code: "fetch-timeout",
                reason: request.url.clone(),
            });
        }
        self.0.fetch(request)
    }
}

#[test]
fn a_reference_without_an_answer_stays_plain_and_warns() {
    let recorded = &links()[0];
    let url = recorded["url"].as_str().unwrap();
    let numbers = ["#125185", "#126681", "godotengine/godot-proposals#11253"];

    let refused = Rate {
        remaining: Some(0),
        ..Rate::default()
    };
    let mut answers = posted(recorded);
    answers.push(titles(
        recorded,
        answer(403, b"{\"message\":\"rate limit\"}".to_vec(), refused),
    ));
    let without_token = link(url, &Recorded::new(answers)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(body(&without_token).html, posted_html(recorded));
    assert_eq!(unknown(&without_token), numbers);

    let slow = resolve_url(
        &Target::parse(url).unwrap(),
        &TimesOut(Recorded::new(posted(recorded))),
        &NoCache,
        &FixedClock,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(body(&slow).html, posted_html(recorded));
    assert_eq!(unknown(&slow), numbers);

    let mut partial = recorded["answer"].clone();
    partial["data"]["r1"] = Value::Null;
    partial["errors"] = json!([{ "type": "NOT_FOUND", "path": ["r1"] }]);
    let mut answers = posted(recorded);
    answers.push(titles(recorded, ok(bytes(&partial))));
    let private = link(url, &Recorded::new(answers)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(unknown(&private), [numbers[2]]);
    assert_eq!(body(&private).html.matches("issue-shorthand").count(), 2);
}
