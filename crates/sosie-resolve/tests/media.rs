use sosie_core::github::Options;
use sosie_core::{Fonts, Item, Limits, Theme};
use sosie_resolve::media::{MEDIA_STOP_BYTES, MEDIA_WAVE};
use sosie_resolve::model::{
    Author, Cost, Event, Html, Image, MarkdownSurface, Origin, ReviewSurface, Thread,
    MAX_INPUT_BYTES,
};
use sosie_resolve::{
    draw, with_media, Fetch, FetchError, NoCache, Rate, Request, Resolved, Response,
};
use std::cell::RefCell;

const CAMO: &str = "https://camo.githubusercontent.com/";
const SIGNED: &str = "https://private-user-images.githubusercontent.com/1/2-a.png";
const LIGHT: &str =
    "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b";
const DARK: &str =
    "https://github.com/user-attachments/assets/a9679f43-3edb-419b-b62a-576e2d82a058";
const PNG: &[u8] = include_bytes!("../../../tests/fixtures/github/media/c99f7efe6f3babb7552a6772e514452b678d3f82d9f49230e0940802e92817b5.png");
const WIDE: &[u8] = include_bytes!("../../../tests/fixtures/github/media/b49017d0c2357892feb15e91ddf9a1d99b800e30f61f9d715f165b5290aa67b1.png");

type Answer = fn(&str) -> Result<Response, FetchError>;

struct Fake {
    seen: RefCell<Vec<String>>,
    answer: Answer,
}

impl Fake {
    fn new(answer: Answer) -> Fake {
        Fake {
            seen: RefCell::new(Vec::new()),
            answer,
        }
    }
}

impl Fetch for Fake {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.seen.borrow_mut().push(request.url.clone());
        (self.answer)(&request.url)
    }
}

fn ok(body: &[u8]) -> Result<Response, FetchError> {
    Ok(Response {
        status: 200,
        body: body.to_vec(),
        rate: Rate::default(),
    })
}

fn png(_: &str) -> Result<Response, FetchError> {
    ok(PNG)
}

fn img(src: &str) -> String {
    format!("<p><a href=\"{src}\"><img src=\"{src}\" alt=\"a\" style=\"max-width: 100%;\"></a></p>")
}

fn markdown(html: String) -> Resolved {
    Resolved::Markdown(MarkdownSurface {
        page: None,
        now: None,
        body: Html {
            html,
            origin: Origin::Posted,
        },
        resolve: None,
        media: Default::default(),
    })
}

fn review(body: String, threads: &[String]) -> Resolved {
    let html = |html: &String| Html {
        html: html.clone(),
        origin: Origin::Posted,
    };
    Resolved::Review(ReviewSurface {
        reactions: Default::default(),
        event: Event::Comment,
        author: Author {
            login: "octo".to_string(),
            avatar: None,
            badges: Vec::new(),
        },
        reviewer_is_author: false,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        now: "2026-12-02T00:00:00Z".to_string(),
        body: Some(html(&body)),
        threads: threads
            .iter()
            .map(|t| Thread {
                reactions: Default::default(),
                path: "a.rs".to_string(),
                label: None,
                collapsed: false,
                rows: Vec::new(),
                range: None,
                body: html(t),
                suggestions: Vec::new(),
                replies: Vec::new(),
                edited: false,
            })
            .collect(),
        linked: false,
        resolve: None,
        media: Default::default(),
        edited: false,
    })
}

#[test]
fn a_review_fetches_each_image_once_and_keeps_no_token() {
    let fetch = Fake::new(png);
    let resolved = review(
        img(&format!("{SIGNED}?jwt=eyJ.first.token")),
        &[
            img(&format!("{SIGNED}?jwt=eyJ.second.token")),
            img(&format!("{CAMO}b")),
        ],
    );
    let out = with_media(resolved, &fetch, &NoCache);
    assert_eq!(
        *fetch.seen.borrow(),
        [format!("{SIGNED}?jwt=eyJ.first.token"), format!("{CAMO}b")]
    );
    let keys: Vec<&String> = out.images().keys().collect();
    assert_eq!(keys, [&format!("{CAMO}b"), &SIGNED.to_string()]);
    let json = out.to_json();
    assert!(!json.contains("eyJ.first.token") && !json.contains("eyJ.second.token"));
    assert_eq!(Resolved::parse(json.as_bytes()).unwrap(), out);
}

#[test]
fn a_body_with_104_images_loads_every_one() {
    let fetch = Fake::new(png);
    let html: String = (0..104).map(|i| img(&format!("{CAMO}{i}"))).collect();
    let out = with_media(markdown(html), &fetch, &NoCache);
    assert_eq!(fetch.seen.borrow().len(), 104);
    assert_eq!(out.images().len(), 104);
    assert!(out
        .images()
        .values()
        .all(|i| matches!(i, Image::Loaded { .. })));
}

#[test]
fn the_257th_image_is_not_requested() {
    let fetch = Fake::new(png);
    let html: String = (0..257).map(|i| img(&format!("{CAMO}{i}"))).collect();
    let out = with_media(markdown(html), &fetch, &NoCache);
    assert_eq!(fetch.seen.borrow().len(), 256);
    assert!(!fetch.seen.borrow().contains(&format!("{CAMO}256")));
    assert_eq!(
        out.images().get(&format!("{CAMO}256")),
        Some(&Image::Unfetched)
    );
}

#[test]
fn an_image_in_a_closed_details_panel_is_not_fetched() {
    let fetch = Fake::new(png);
    let html = format!(
        "<details><summary>Logs</summary>{}</details><details open><summary>Shown</summary>{}</details>",
        img(&format!("{CAMO}closed")),
        img(&format!("{CAMO}open"))
    );
    with_media(markdown(html), &fetch, &NoCache);
    assert_eq!(*fetch.seen.borrow(), [format!("{CAMO}open")]);
}

#[test]
fn no_wave_starts_once_the_loaded_bytes_reach_the_threshold() {
    struct Waves(RefCell<Vec<usize>>);
    impl Fetch for Waves {
        fn fetch(&self, _: &Request) -> Result<Response, FetchError> {
            ok(&vec![0x89u8; MEDIA_STOP_BYTES / MEDIA_WAVE])
        }
        fn fetch_all(&self, requests: &[Request]) -> Vec<Result<Response, FetchError>> {
            self.0.borrow_mut().push(requests.len());
            requests.iter().map(|r| self.fetch(r)).collect()
        }
    }
    let fetch = Waves(RefCell::new(Vec::new()));
    let html: String = (0..3 * MEDIA_WAVE)
        .map(|i| img(&format!("{CAMO}{i}")))
        .collect();
    let out = with_media(markdown(html), &fetch, &NoCache);
    assert_eq!(*fetch.0.borrow(), [MEDIA_WAVE]);
    assert_eq!(out.images().len(), 3 * MEDIA_WAVE);
    assert!(out.to_json().len() <= MAX_INPUT_BYTES);
}

#[test]
fn refused_hosts_and_failed_answers_leave_the_image_absent() {
    let fetch = Fake::new(|url| match url {
        u if u.ends_with("404") => Ok(Response {
            status: 404,
            body: Vec::new(),
            rate: Rate::default(),
        }),
        _ => Err(FetchError {
            code: "fetch-failed",
            reason: format!("{url}: reset"),
        }),
    });
    let html = [
        img("https://example.com/a.png"),
        img(&format!("{CAMO}404")),
        img(&format!("{CAMO}reset")),
    ]
    .concat();
    let out = with_media(markdown(html), &fetch, &NoCache);
    assert_eq!(fetch.seen.borrow().len(), 2);
    let states: Vec<&Image> = out.images().values().collect();
    assert_eq!(
        states,
        [&Image::Broken, &Image::Unfetched, &Image::Unfetched]
    );
}

fn status(status: u16) -> Result<Response, FetchError> {
    Ok(Response {
        status,
        body: Vec::new(),
        rate: Rate::default(),
    })
}

#[test]
fn github_s_own_addresses_are_requested_only_for_badges_raw_files_and_attachments() {
    let asked = |url: &str| {
        let fetch = Fake::new(png);
        with_media(markdown(img(url)), &fetch, &NoCache);
        let seen = fetch.seen.take();
        assert!(seen.is_empty() || seen == [url], "{url}: {seen:?}");
        !seen.is_empty()
    };
    for url in [
        "https://github.com/o/r/actions/workflows/ci.yml/badge.svg",
        "https://github.com/o/r/actions/workflows/ci.yml/badge.svg?branch=main",
        "https://github.com/o/r/workflows/CI%20build/badge.svg",
        "https://github.com/o/.github/raw/main/a.png",
        "https://github.com/o/r/raw/refs/heads/main/docs/100%25%20done.png?raw=true",
        "https://raw.githubusercontent.com/o/r/main/a.png",
        "https://avatars.githubusercontent.com/u/1?v=4",
        "https://avatars0.githubusercontent.com/u/1",
        "https://avatars1.githubusercontent.com/u/1",
        "https://avatars2.githubusercontent.com/u/1",
        "https://avatars3.githubusercontent.com/u/1",
        LIGHT,
    ] {
        assert!(asked(url), "{url}");
    }
    for url in [
        "https://github.com/user-attachments/assets",
        "https://github.com/user-attachments/assets/",
        "https://github.com/user-attachments/assets/a.png",
        "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331g",
        "https://github.com/user-attachments/assets/c36722dfb1124b1480e3cd91ded8331b",
        "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b/",
        "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b/x",
        "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b?a=1",
        "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b#a",
        "https://github.com/user-attachments/assets/../c36722df-b112-4b14-80e3-cd91ded8331b",
        "https://github.com/user-attachments/files/1/c36722df-b112-4b14-80e3-cd91ded8331b",
        "https://GitHub.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b",
        "http://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b",
        "https://github-production-user-asset-6210df.s3.amazonaws.com/1/2-a.png?X-Amz-Signature=A",
        "https://github.com/login",
        "https://github.com/o/r",
        "https://github.com/o/r/badge.svg",
        "https://github.com/o/r/issues/1/badge.svg",
        "https://github.com/o/r/workflows/a/b/badge.svg",
        "https://github.com/o/r/actions/workflows/badge.svg",
        "https://github.com/o/r/actions/runs/1/badge.svg",
        "https://github.com/o/r/actions/workflows/ci.yml/badge.svg/x",
        "https://github.com/o/r/blob/main/a.png",
        "https://github.com/o/r/raw/main",
        "https://github.com/o/r/raw/main/./a.png",
        "https://github.com/o/r/raw/main/%2E/a.png",
        "https://github.com/o/r/raw/main/a%0Ab.png",
        "https://github.com/o/r/raw/main/a%7F.png",
        "https://github.com/a~b/r/raw/main/a.png",
        "https://github.com/o/a b/raw/main/a.png",
        "https://www.github.com/o/r/raw/main/a.png",
        "https://GitHub.com/o/r/raw/main/a.png",
        "https://github.com/o/r/raw/main/../../settings",
        "https://github.com/o/r/raw/main/%2e%2e/%2E%2E/settings",
        "https://github.com/o/r/raw/main/%252e%252e/settings",
        "https://github.com/o/r/raw/main/..%2f..%2fsettings",
        "https://github.com/o/r/raw/main/docs%2Fa.png",
        "https://github.com/o/r/raw/main/docs%252Fa.png",
        "https://github.com/o/r/raw/main/docs%5Ca.png",
        "https://github.com/o/r/raw/main/docs\\a.png",
        "https://github.com/o/r/raw//main/a.png",
        "https://github.com/../r/raw/main/a.png",
        "https://github.com/o%2Fr/raw/raw/main/a.png",
        "https://github.com/o/r/workflows/..%2Fa/badge.svg",
        "https://github.com/o/r/workflows/../badge.svg",
        "https://github.com.evil.example/o/r/raw/main/a.png",
        "https://github.com@evil.example/o/r/raw/main/a.png",
        "https://github.com:8443/o/r/raw/main/a.png",
        "https://gist.github.com/o/r/raw/main/a.png",
        "http://github.com/o/r/raw/main/a.png",
        "https://avatars4.githubusercontent.com/u/1",
        "https://raw.githubusercontent.com.evil.example/o/r/main/a.png",
        "https://media.githubusercontent.com/media/o/r/main/a.png",
    ] {
        assert!(!asked(url), "{url}");
    }
}

#[test]
fn badges_of_two_branches_are_two_images() {
    let badge = "https://github.com/o/r/actions/workflows/ci.yml/badge.svg";
    let fetch = Fake::new(|url| match url.contains("branch=main") {
        true => ok(PNG),
        false => status(404),
    });
    let html = [
        img(&format!("{badge}?branch=main&amp;style=plastic")),
        img(&format!("{badge}?branch=dev&amp;style=plastic")),
    ]
    .concat();
    let out = with_media(markdown(html), &fetch, &NoCache);
    assert_eq!(
        *fetch.seen.borrow(),
        [
            format!("{badge}?branch=main&style=plastic"),
            format!("{badge}?branch=dev&style=plastic")
        ]
    );
    let states: Vec<bool> = out.images().values().map(|i| *i == Image::Broken).collect();
    assert_eq!(states, [true, false]);
    let opts = Options::new(400.0, Theme::Light);
    let drawn = draw::layout(&out, &Fonts::new(), &opts).unwrap();
    let images = drawn.list.items.iter();
    let sizes: Vec<bool> = images
        .filter_map(|i| match i {
            Item::Image { bitmap, .. } => Some(bitmap.width > 32),
            _ => None,
        })
        .collect();
    assert_eq!(sizes, [true, false]);
}

#[test]
fn a_busy_host_and_a_large_file_pointer_are_no_broken_image() {
    let raw = "https://raw.githubusercontent.com/o/r/main";
    let fetch = Fake::new(|url| match url.rsplit('/').next() {
        Some("busy") => status(429),
        Some("gone") => status(404),
        _ => ok(b"version https://git-lfs.github.com/spec/v1\noid sha256:1\nsize 9\n"),
    });
    let html: String = ["busy", "gone", "large"]
        .iter()
        .map(|name| img(&format!("{raw}/{name}")))
        .collect();
    let out = with_media(markdown(html), &fetch, &NoCache);
    let states: Vec<&Image> = out.images().values().collect();
    assert_eq!(
        states,
        [&Image::Unfetched, &Image::Broken, &Image::Unfetched]
    );
}

fn themed(light: &str, dark: &str) -> String {
    format!("<p><themed-picture data-catalyst-inline=\"true\"><picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"{dark}\"><img alt=\"CPU time\" src=\"{light}\"></picture></themed-picture></p>")
}

#[test]
fn an_attachment_outside_a_picture_draws() {
    let fetch = Fake::new(png);
    let out = with_media(markdown(img(LIGHT)), &fetch, &NoCache);
    assert_eq!(*fetch.seen.borrow(), [LIGHT]);
    for theme in [Theme::Light, Theme::Dark] {
        let drawn = draw::layout(&out, &Fonts::new(), &Options::new(454.0, theme)).unwrap();
        assert_eq!(drawn.report.warnings, []);
        let images = drawn.list.items.iter();
        assert_eq!(
            images.filter(|i| matches!(i, Item::Image { .. })).count(),
            1
        );
    }
}

#[test]
fn a_picture_with_attachments_draws_one_for_each_theme() {
    let fetch = Fake::new(|url| ok(if url == DARK { WIDE } else { PNG }));
    let out = with_media(markdown(themed(LIGHT, DARK)), &fetch, &NoCache);
    assert_eq!(*fetch.seen.borrow(), [DARK, LIGHT]);
    let width = |theme| {
        let drawn = draw::layout(&out, &Fonts::new(), &Options::new(800.0, theme)).unwrap();
        assert_eq!(drawn.report.warnings, []);
        let mut items = drawn.list.items.iter();
        items.find_map(|i| match i {
            Item::Image { bitmap, .. } => Some(bitmap.width),
            _ => None,
        })
    };
    assert_ne!(width(Theme::Light), None);
    assert_ne!(width(Theme::Dark), None);
    assert_ne!(width(Theme::Light), width(Theme::Dark));
}

#[test]
fn an_attachment_without_an_image_warns_missing_media() {
    let mp4 = |_: &str| ok(b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2");
    let login = |_: &str| {
        Err(FetchError {
            code: "fetch-refused",
            reason: "redirects outside the image hosts".to_string(),
        })
    };
    let answers: [Answer; 5] = [
        |_| status(404),
        |_| status(403),
        |_| status(500),
        login,
        mp4,
    ];
    for (i, answer) in answers.into_iter().enumerate() {
        let out = with_media(markdown(themed(LIGHT, DARK)), &Fake::new(answer), &NoCache);
        let absent = out.images().values().all(|i| *i == Image::Unfetched);
        assert_eq!(absent, i < 4, "{i}");
        let drawn = draw::layout(&out, &Fonts::new(), &Options::new(454.0, Theme::Light)).unwrap();
        let codes = drawn.report.warnings.iter().map(|w| w.code.as_str());
        assert!(codes.clone().count() > 0, "{i}");
        assert!(codes.clone().all(|c| c == "missing-media"), "{i}");
    }
}

#[test]
fn an_address_stays_as_its_author_wrote_it() {
    let raw = "https://raw.githubusercontent.com/o/r/main";
    let badge = "https://github.com/o/r/workflows/CI/badge.svg?token=B";
    let html = [
        img(&format!("{raw}/a.png?token=A")),
        format!("<p>{raw}/it's.png?token=C <code>curl {raw}/install.sh?token=D</code></p>"),
        img(badge),
    ]
    .concat();
    let out = with_media(markdown(html.clone()), &Fake::new(png), &NoCache);
    let Resolved::Markdown(surface) = &out else {
        panic!("another surface");
    };
    assert_eq!(surface.body.html, html);
    let keys: Vec<&String> = out.images().keys().collect();
    assert_eq!(keys, [badge, &format!("{raw}/a.png")]);
}

#[test]
fn two_8_mib_screenshots_in_one_comment_both_load() {
    let html = format!("{}{}", img(&format!("{CAMO}a")), img(&format!("{CAMO}b")));
    let fetch = Fake::new(|_| ok(&vec![0x89u8; 8 << 20]));
    let out = with_media(markdown(html), &fetch, &NoCache);
    assert!(out
        .images()
        .values()
        .all(|i| matches!(i, Image::Loaded { .. })));
    assert_eq!(out.images().len(), 2);
    let json = out.to_json();
    assert!(json.len() <= MAX_INPUT_BYTES);
    assert_eq!(Resolved::parse(json.as_bytes()).unwrap(), out);
}

#[test]
fn an_image_that_would_push_the_file_past_32_mib_is_absent() {
    let base = markdown(format!(
        "{}{}",
        img(&format!("{CAMO}a")),
        img(&format!("{CAMO}b"))
    ));
    let free = MAX_INPUT_BYTES - base.to_json().len();
    let padding = "x".repeat(free - 5 * (1 << 20));
    let Resolved::Markdown(mut m) = base else {
        unreachable!()
    };
    m.body.html.push_str(&padding);
    let fetch = Fake::new(|_| ok(&vec![0x89u8; 3 << 20]));
    let out = with_media(Resolved::Markdown(m), &fetch, &NoCache);
    let states: Vec<&Image> = out.images().values().collect();
    assert!(matches!(states[0], Image::Loaded { .. }));
    assert_eq!(states[1], &Image::Unfetched);
    assert!(out.to_json().len() <= MAX_INPUT_BYTES);
}

fn padded(html: &str, by: usize) -> Resolved {
    let Resolved::Markdown(mut m) = markdown(html.to_string()) else {
        unreachable!()
    };
    m.resolve = Some(Cost {
        calls: 1,
        ms: 1,
        context: "x".repeat(by),
        origin: Origin::Posted,
        warnings: Vec::new(),
    });
    Resolved::Markdown(m)
}

#[test]
fn each_image_fills_the_file_up_to_its_last_byte() {
    let urls = [
        format!("{CAMO}a"),
        "https://example.com/&quot;b&quot;\\\u{1}\u{fc}.png".to_string(),
        format!("{CAMO}c"),
    ];
    let fetch = Fake::new(png);
    for (count, all, without_room) in [
        (1, (1, 1), (0, 1)),
        (2, (1, 2), (1, 1)),
        (3, (2, 3), (1, 3)),
    ] {
        let html: String = urls[..count].iter().map(|u| img(u)).collect();
        let resolve = |by| {
            let out = with_media(padded(&html, by), &fetch, &NoCache);
            let images = out.images().values();
            let loaded = images.filter(|i| matches!(i, Image::Loaded { .. }));
            ((loaded.count(), out.images().len()), out.to_json().len())
        };
        let (states, bytes) = resolve(0);
        assert_eq!(states, all);
        let free = MAX_INPUT_BYTES - bytes;
        assert_eq!(resolve(free), (all, MAX_INPUT_BYTES));
        assert_eq!(resolve(free + 1).0, without_room, "{count}");
    }
}

#[test]
fn an_image_without_room_for_its_state_is_left_out() {
    let html = img(&format!("{CAMO}a"));
    let resolve = |by| {
        let fetch = Fake::new(|url| {
            Err(FetchError {
                code: "fetch-failed",
                reason: format!("{url}: reset"),
            })
        });
        with_media(padded(&html, by), &fetch, &NoCache)
    };
    let free = MAX_INPUT_BYTES - resolve(0).to_json().len();
    let last = resolve(free);
    assert_eq!(last.images().len(), 1);
    assert_eq!(last.to_json().len(), MAX_INPUT_BYTES);
    assert_eq!(resolve(free + 1), padded(&html, free + 1));
}

#[test]
fn a_resolved_image_draws_and_an_absent_one_reports_missing_media() {
    let fonts = Fonts::new();
    let opts = Options::new(454.0, Theme::Light);
    let html = format!(
        "{}{}",
        img(&format!("{CAMO}a")),
        img("https://example.com/b.png")
    );
    let out = with_media(markdown(html), &Fake::new(png), &NoCache);
    let drawn = draw::layout(&out, &fonts, &opts).unwrap();
    let images = drawn
        .list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Image { .. }))
        .count();
    assert_eq!(images, 1);
    assert!(drawn
        .report
        .warnings
        .iter()
        .any(|w| w.code.as_str() == "missing-media"));
}

#[test]
fn a_signed_image_url_reaches_the_resolved_file_without_its_query() {
    let html = format!(
        "<p><a href=\"{SIGNED}?jwt=eyJ.a&amp;x=1\"><img src=\"{SIGNED}?jwt=eyJ.a&amp;x=1\" alt=\"a\"></a> https://github.com/o/r?tab=1</p>"
    );
    let out = sosie_resolve::redacted(markdown(html));
    let Resolved::Markdown(m) = &out else {
        unreachable!()
    };
    assert_eq!(
        m.body.html,
        format!("<p><a href=\"{SIGNED}\"><img src=\"{SIGNED}\" alt=\"a\"></a> https://github.com/o/r?tab=1</p>")
    );
}

#[test]
fn a_review_s_body_and_threads_share_one_retained_budget() {
    let fonts = Fonts::new();
    let out = with_media(
        review(
            img(&format!("{CAMO}a")),
            &[img(&format!("{CAMO}b")), img(&format!("{CAMO}c"))],
        ),
        &Fake::new(png),
        &NoCache,
    );
    let retained = |limits: Limits| -> Vec<u64> {
        let opts = Options {
            limits,
            ..Options::new(800.0, Theme::Light)
        };
        draw::layout(&out, &fonts, &opts)
            .unwrap()
            .list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Image { bitmap, .. } => Some(bitmap.premultiplied.len() as u64),
                _ => None,
            })
            .collect()
    };
    let all = retained(Limits::default());
    assert_eq!(all.len(), 3);
    let two = retained(Limits {
        max_media_retained: all[0] + all[1],
        ..Limits::default()
    });
    assert_eq!(two.len(), 2);
}

#[test]
fn images_in_a_closed_panel_leave_the_budget_to_visible_ones() {
    let hidden: String = (0..20).map(|i| img(&format!("{CAMO}hidden-{i}"))).collect();
    let visible = format!("{CAMO}visible");
    let html = format!(
        "<details><summary>Closed</summary>{hidden}</details><details open><summary>Open</summary>{}</details>",
        img(&visible)
    );
    let fetch = Fake::new(png);
    let out = with_media(markdown(html), &fetch, &NoCache);
    assert_eq!(*fetch.seen.borrow(), [visible]);
    let drawn = draw::layout(&out, &Fonts::new(), &Options::new(454.0, Theme::Light)).unwrap();
    let images = drawn
        .list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Image { .. }))
        .count();
    assert_eq!((images, drawn.report.warnings.len()), (1, 0));
}
