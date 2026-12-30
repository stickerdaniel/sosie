#![forbid(unsafe_code)]

use sosie_resolve::media::{is_media, redact, redirects_to_media};
use sosie_resolve::{Accept, Fetch, FetchError, Method, Rate, Request, Response, AVATARS};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport,
};
use ureq::Agent;

pub const API_HOST: &str = "api.github.com";
pub const MAX_REDIRECTS: usize = 3;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const EARLY_TIMEOUT: Duration = Duration::from_secs(3);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY: u64 = 16 << 20;
pub const WORKERS: usize = 8;
pub const API_WORKERS: usize = 6;
const DECODED_ROUNDS: usize = 8;

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => match (v6.to_ipv4_mapped(), v6.segments()) {
            (Some(v4), _) => is_public_v4(v4),
            (None, [0x0064, 0xff9b, 0, 0, 0, 0, ..]) => {
                let [.., a, b, c, d] = v6.octets();
                is_public_v4(Ipv4Addr::new(a, b, c, d))
            }
            _ => is_public_v6(v6),
        },
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && ip.octets()[2] == 0)
        || (a == 198 && (18..20).contains(&b))
        || a >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80
        || (first & 0xffc0) == 0xfec0
        || first == 0x2001 && ip.segments()[1] == 0x0db8
        || first == 0x0064 && ip.segments()[1] == 0xff9b)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

impl From<Refusal> for FetchError {
    fn from(refusal: Refusal) -> FetchError {
        FetchError {
            code: "fetch-refused",
            reason: refusal.0,
        }
    }
}

pub fn check_addresses(host: &str, addrs: &[SocketAddr], allow: &[IpAddr]) -> Result<(), Refusal> {
    match addrs
        .iter()
        .find(|a| !is_public(a.ip()) && !allow.contains(&a.ip()))
    {
        Some(bad) => Err(Refusal(format!(
            "{host} resolves to {}, a loopback, private or link-local address",
            bad.ip()
        ))),
        None => Ok(()),
    }
}

pub fn check_url(url: &str) -> Result<String, Refusal> {
    let shown = redact(url);
    let uri: Uri = url
        .parse()
        .map_err(|_| Refusal(format!("{shown} is not a URL")))?;
    if uri.scheme_str() != Some("https") {
        return Err(Refusal(format!("{shown} is not an https URL")));
    }
    let host = uri
        .host()
        .ok_or_else(|| Refusal(format!("{shown} names no host")))?;
    if uri.authority().is_some_and(|a| a.as_str().contains('@')) {
        return Err(Refusal(format!("{shown} carries credentials")));
    }
    Ok(host.to_ascii_lowercase())
}

pub fn sends_token(url: &str) -> bool {
    check_url(url).is_ok_and(|host| host == API_HOST) && !climbs(url)
}

fn keeps_token(asked: &str, url: &str) -> bool {
    sends_token(url)
        && (url == asked
            || file_of(asked, "repos", 2)
                .is_none_or(|f| file_of(url, "repositories", 1) == Some(f)))
}

fn file_of<'a>(url: &'a str, collection: &str, names: usize) -> Option<&'a str> {
    let path = url.strip_prefix("https://api.github.com/")?;
    let rest = path.strip_prefix(collection)?.strip_prefix('/')?;
    rest.splitn(names + 1, '/')
        .nth(names)?
        .strip_prefix("contents/")
}

fn climbs(url: &str) -> bool {
    let mut path = url.split(['?', '#']).next().unwrap_or(url).to_string();
    for _ in 0..DECODED_ROUNDS {
        if path.split(['/', '\\']).any(|s| matches!(s, "." | "..")) {
            return true;
        }
        let once = ["%2e", "%2E", "%2f", "%2F", "%5c", "%5C", "%25"]
            .iter()
            .zip([".", ".", "/", "/", "\\", "\\", "%"])
            .fold(path.clone(), |p, (code, c)| p.replace(code, c));
        if once == path {
            return false;
        }
        path = once;
    }
    true
}

#[derive(Clone, Debug)]
struct PolicyResolver {
    allow: Vec<IpAddr>,
}

impl Resolver for PolicyResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = DefaultResolver::default().resolve(uri, config, timeout)?;
        let host = uri.host().unwrap_or_default();
        check_addresses(host, &addrs, &self.allow)
            .map_err(|refusal| ureq::Error::Other(Box::new(refusal)))?;
        Ok(addrs)
    }
}

type Kept = Arc<Mutex<Option<Box<dyn Transport>>>>;

#[derive(Debug)]
struct Early(Kept);

impl<In: Transport> Connector<In> for Early {
    type Out = Box<dyn Transport>;

    fn connect(
        &self,
        _: &ConnectionDetails,
        opened: Option<In>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        let Ok(mut kept) = self.0.lock() else {
            return Ok(None);
        };
        let Some(opened) = opened else {
            return Ok(kept.take());
        };
        *kept = Some(Box::new(opened));
        Ok(None)
    }
}

pub struct Raw {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
    pub rate: Rate,
}

pub struct Hop<'a> {
    pub method: Method,
    pub accept: Accept,
    pub url: &'a str,
    pub token: Option<&'a str>,
    pub body: Option<&'a [u8]>,
    pub timeout: Duration,
}

pub fn follow(
    request: &Request,
    token: Option<&str>,
    deadline: Instant,
    mut send: impl FnMut(&Hop<'_>) -> Result<Raw, FetchError>,
) -> Result<Response, FetchError> {
    let media = is_media(&request.url);
    let api = check_url(&request.url).is_ok_and(|host| host == API_HOST);
    let mut url = request.url.clone();
    let mut method = request.method;
    let mut body = request.body.clone();
    for hop in 0..=MAX_REDIRECTS {
        check_url(&url)?;
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(FetchError {
                code: "fetch-timeout",
                reason: format!(
                    "{}: the resolve took longer than {} s",
                    redact(&url),
                    TOTAL_TIMEOUT.as_secs()
                ),
            });
        }
        let raw = send(&Hop {
            method,
            accept: request.accept,
            url: &url,
            token: token.filter(|_| api && keeps_token(&request.url, &url)),
            body: body.as_deref(),
            timeout: left.min(REQUEST_TIMEOUT),
        })?;
        if !matches!(raw.status, 301 | 302 | 303 | 307 | 308) {
            return Ok(Response {
                status: raw.status,
                body: raw.body,
                rate: raw.rate,
            });
        }
        if hop == MAX_REDIRECTS {
            break;
        }
        let location = raw.location.ok_or_else(|| FetchError {
            code: "fetch-redirect",
            reason: format!("{}: HTTP {} without a Location", redact(&url), raw.status),
        })?;
        let next = resolve_location(&url, &location)?;
        if media && !redirects_to_media(&url, &next) {
            return Err(Refusal(format!(
                "{} redirects outside the image hosts",
                redact(&request.url)
            ))
            .into());
        }
        if raw.status == 303 || (method == Method::Post && matches!(raw.status, 301 | 302)) {
            method = Method::Get;
            body = None;
        }
        if body.is_some() && check_url(&next)? != API_HOST {
            return Err(
                Refusal(format!("{} redirects a text to another host", redact(&url))).into(),
            );
        }
        url = next;
    }
    Err(FetchError {
        code: "fetch-redirect",
        reason: format!(
            "{} redirects more than {MAX_REDIRECTS} times",
            redact(&request.url)
        ),
    })
}

fn resolve_location(base: &str, location: &str) -> Result<String, Refusal> {
    if location.starts_with("https://") || location.starts_with("http://") {
        return Ok(location.to_string());
    }
    let uri: Uri = base
        .parse()
        .map_err(|_| Refusal(format!("{} is not a URL", redact(base))))?;
    let authority = uri.authority().map(|a| a.as_str()).unwrap_or_default();
    if let Some(rest) = location.strip_prefix("//") {
        return Ok(format!("https://{rest}"));
    }
    if location.starts_with('/') {
        return Ok(format!("https://{authority}{location}"));
    }
    Err(Refusal(format!(
        "{} redirects to a relative location",
        redact(base)
    )))
}

pub struct Net {
    agent: Agent,
    resolver: PolicyResolver,
    avatars: String,
    kept: Kept,
    token: Option<String>,
    deadline: Instant,
    user_agent: String,
}

impl Net {
    pub fn new(token: Option<String>, allow: Vec<IpAddr>) -> Net {
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .https_only(true)
            .proxy(None)
            .build();
        Net::with_config(config, token, allow)
    }

    fn with_config(config: Config, token: Option<String>, allow: Vec<IpAddr>) -> Net {
        let resolver = PolicyResolver { allow };
        Net {
            agent: Agent::with_parts(config, DefaultConnector::new(), resolver.clone()),
            resolver,
            avatars: AVATARS.to_string(),
            kept: Kept::default(),
            token: token.filter(|t| !t.is_empty()),
            deadline: Instant::now() + TOTAL_TIMEOUT,
            user_agent: format!("sosie/{}", env!("CARGO_PKG_VERSION")),
        }
    }

    pub fn from_env() -> Net {
        let token = std::env::var("GH_TOKEN")
            .ok()
            .filter(|t| !t.is_empty())
            .or_else(|| std::env::var("GITHUB_TOKEN").ok());
        Net::new(token, Vec::new())
    }

    fn agent_over(&self, connector: impl Connector) -> Agent {
        let config = self.agent.config().clone();
        Agent::with_parts(config, connector, self.resolver.clone())
    }

    fn connect_early(&self) -> std::io::Result<JoinHandle<()>> {
        let agent = self.agent_over(DefaultConnector::new().chain(Early(self.kept.clone())));
        let request = agent.get(&self.avatars).config();
        let request = request.timeout_global(Some(REQUEST_TIMEOUT)).build();
        Builder::new().spawn(move || drop(request.call()))
    }

    fn send_early(&self, hop: &Hop<'_>) -> Option<Raw> {
        if !hop.url.starts_with(&self.avatars) {
            return None;
        }
        let opened = self.kept.lock().ok()?.take()?;
        let agent = self.agent_over(Early(Arc::new(Mutex::new(Some(opened)))));
        self.send_with(
            &agent,
            &Hop {
                token: None,
                timeout: hop.timeout.min(EARLY_TIMEOUT),
                ..*hop
            },
        )
        .ok()
    }

    fn send(&self, hop: &Hop<'_>) -> Result<Raw, FetchError> {
        let start = Instant::now();
        if let Some(raw) = self.send_early(hop) {
            return Ok(raw);
        }
        let timeout = hop.timeout.saturating_sub(start.elapsed());
        self.send_with(&self.agent, &Hop { timeout, ..*hop })
    }

    fn send_with(&self, agent: &Agent, hop: &Hop<'_>) -> Result<Raw, FetchError> {
        let fail = |e: ureq::Error| match &e {
            ureq::Error::Other(cause) if cause.is::<Refusal>() => Refusal(cause.to_string()).into(),
            _ => FetchError {
                code: "fetch-failed",
                reason: format!("{}: {e}", redact(hop.url)),
            },
        };
        let accept = hop.accept.media_type();
        let mut response = match (hop.method, hop.body) {
            (Method::Post, body) => {
                let mut b = agent
                    .post(hop.url)
                    .config()
                    .timeout_global(Some(hop.timeout))
                    .build()
                    .header("User-Agent", &self.user_agent)
                    .header("Accept", accept)
                    .header("X-GitHub-Api-Version", "2022-11-28")
                    .header("Content-Type", "application/json");
                if let Some(t) = hop.token {
                    b = b.header("Authorization", &format!("Bearer {t}"));
                }
                b.send(body.unwrap_or_default()).map_err(fail)?
            }
            (Method::Get, _) => {
                let mut b = agent
                    .get(hop.url)
                    .config()
                    .timeout_global(Some(hop.timeout))
                    .build()
                    .header("User-Agent", &self.user_agent)
                    .header("Accept", accept)
                    .header("X-GitHub-Api-Version", "2022-11-28");
                if let Some(t) = hop.token {
                    b = b.header("Authorization", &format!("Bearer {t}"));
                }
                b.call().map_err(fail)?
            }
        };
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let location = header("location");
        let number = |name: &str| header(name).as_deref().and_then(Rate::header);
        let rate = Rate {
            remaining: number("x-ratelimit-remaining"),
            reset: number("x-ratelimit-reset"),
            retry_after: number("retry-after"),
        };
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(fail)?;
        Ok(Raw {
            status,
            location,
            body,
            rate,
        })
    }
}

impl Fetch for Net {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        follow(request, self.token.as_deref(), self.deadline, |hop| {
            self.send(hop)
        })
    }

    fn fetch_all(&self, requests: &[Request]) -> Vec<Result<Response, FetchError>> {
        parallel(requests, workers(requests), |r| self.fetch(r))
    }

    fn open_avatars(&self) {
        let _ = self.connect_early();
    }
}

fn workers(requests: &[Request]) -> usize {
    if requests.iter().any(|r| sends_token(&r.url)) {
        API_WORKERS
    } else {
        WORKERS
    }
}

fn parallel<T: Sync, R: Send>(items: &[T], workers: usize, run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers.min(items.len()) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(i) else { break };
                let out = run(item);
                if let Ok(mut slot) = results[i].lock() {
                    *slot = Some(out);
                }
            });
        }
    });
    results
        .into_iter()
        .map(|r| r.into_inner().ok().flatten().expect("every item ran"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, ErrorKind, Write};
    use std::net::{TcpListener, TcpStream};
    use ureq::unversioned::transport::{Buffers, LazyBuffers};

    #[test]
    fn private_and_local_addresses_are_refused() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.9",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b::7f00:1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "140.82.112.6",
            "185.199.108.133",
            "2606:50c0:8000::154",
            "64:ff9b::8c52:7006",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        let local: SocketAddr = "127.0.0.1:443".parse().unwrap();
        assert!(check_addresses("x", &[local], &[]).is_err());
        assert!(check_addresses("x", &[local], &[local.ip()]).is_ok());
    }

    #[test]
    fn the_net_fetch_refuses_a_host_that_resolves_to_loopback() {
        let net = Net::new(Some("secret".to_string()), Vec::new());
        let err = net
            .fetch(&Request {
                method: Method::Get,
                url: "https://localhost/".to_string(),
                body: None,
                accept: Accept::Json,
            })
            .unwrap_err();
        assert_eq!(err.code, "fetch-refused", "{err}");
    }

    #[test]
    fn every_request_of_a_batch_keeps_its_own_refusal() {
        let net = Net::new(None, Vec::new());
        let request = Request {
            method: Method::Get,
            url: "https://localhost/".to_string(),
            body: None,
            accept: Accept::Json,
        };
        let other = net
            .fetch_all(&vec![request; 4000])
            .into_iter()
            .map(|answer| answer.unwrap_err())
            .find(|e| e.code != "fetch-refused");
        assert_eq!(other, None);
    }

    #[test]
    fn plain_http_is_refused() {
        let net = Net::new(None, Vec::new());
        let err = net
            .fetch(&Request {
                method: Method::Get,
                url: "http://api.github.com/".to_string(),
                body: None,
                accept: Accept::Json,
            })
            .unwrap_err();
        assert_eq!(err.code, "fetch-refused");
    }

    #[test]
    fn errors_for_a_signed_image_name_it_without_its_query() {
        let signed = "private-user-images.githubusercontent.com/1/2-a.png?jwt=eyJ.synthetic.token";
        let net = Net::new(None, Vec::new());
        let refused = net
            .fetch(&Request {
                method: Method::Get,
                url: format!("http://{signed}"),
                body: None,
                accept: Accept::Json,
            })
            .unwrap_err();
        let req = Request {
            method: Method::Get,
            url: format!("https://{signed}"),
            body: None,
            accept: Accept::Json,
        };
        let failed = follow(&req, None, Instant::now() + TOTAL_TIMEOUT, |_| {
            Ok(Raw {
                status: 302,
                location: None,
                body: Vec::new(),
                rate: Rate::default(),
            })
        })
        .unwrap_err();
        let relative = follow(&req, None, Instant::now() + TOTAL_TIMEOUT, |_| {
            Ok(Raw {
                status: 302,
                location: Some("?jwt=eyJ.fresh.token".to_string()),
                body: Vec::new(),
                rate: Rate::default(),
            })
        })
        .unwrap_err();
        let redirected = [
            "https://outside.example/a.png?jwt=eyJ.redirect.synthetic",
            "http://outside.example/a.png?jwt=eyJ.redirect.synthetic",
            "https://[outside?jwt=eyJ.redirect.synthetic",
            "http://private-user-images.githubusercontent.com/1/b.png?jwt=eyJ.redirect.synthetic",
        ]
        .map(|location| {
            follow(&req, None, Instant::now() + TOTAL_TIMEOUT, |hop| {
                Ok(Raw {
                    status: if hop.url == req.url { 302 } else { 200 },
                    location: Some(location.to_string()),
                    body: Vec::new(),
                    rate: Rate::default(),
                })
            })
            .unwrap_err()
        });
        for err in [refused, failed, relative].into_iter().chain(redirected) {
            assert!(err.reason.contains("2-a.png"), "{err}");
            assert!(!err.reason.contains("eyJ"), "{err}");
        }
    }

    #[test]
    fn an_image_request_stays_on_the_image_hosts_without_the_token() {
        let run = |url: &str| {
            let req = Request {
                method: Method::Get,
                url: url.to_string(),
                body: None,
                accept: Accept::Json,
            };
            let mut seen = Vec::new();
            let out = follow(
                &req,
                Some("secret"),
                Instant::now() + TOTAL_TIMEOUT,
                |hop| {
                    seen.push((hop.url.to_string(), hop.token.map(str::to_string)));
                    let api = hop.url.starts_with("https://api.github.com/");
                    Ok(Raw {
                        status: if api { 200 } else { 302 },
                        location: Some("https://api.github.com/user".to_string()),
                        body: Vec::new(),
                        rate: Rate::default(),
                    })
                },
            );
            (out.map(|r| r.status), seen)
        };
        let (image, seen) = run("https://camo.githubusercontent.com/a");
        assert_eq!(image.unwrap_err().code, "fetch-refused");
        assert_eq!(
            seen,
            [("https://camo.githubusercontent.com/a".to_string(), None)]
        );
        for url in IMAGES {
            let (image, seen) = run(url);
            assert_eq!(image.unwrap_err().code, "fetch-refused", "{url}");
            assert_eq!(seen, [(url.to_string(), None)]);
        }
    }

    const ATTACHMENT: &str =
        "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b";
    const FILE: &str = "https://github-production-user-asset-6210df.s3.amazonaws.com/63877413/765842631-c36722df-b112-4b14-80e3-cd91ded8331b.webp?X-Amz-Signature=SYNTHETIC";

    const IMAGES: [&str; 9] = [
        ATTACHMENT,
        "https://github.com/o/r/actions/workflows/ci.yml/badge.svg",
        "https://github.com/o/r/raw/main/a.png",
        "https://raw.githubusercontent.com/o/r/main/a.png",
        "https://avatars.githubusercontent.com/u/1",
        "https://avatars0.githubusercontent.com/u/1",
        "https://avatars1.githubusercontent.com/u/1",
        "https://avatars2.githubusercontent.com/u/1",
        "https://avatars3.githubusercontent.com/u/1",
    ];

    fn get(url: &str) -> Request {
        Request {
            method: Method::Get,
            url: url.to_string(),
            body: None,
            accept: Accept::Any,
        }
    }

    #[test]
    fn an_image_redirect_ends_at_a_login_page_and_at_every_other_path() {
        let raw = "https://github.com/o/r/raw/main/a.png";
        for (location, allowed) in [
            ("https://raw.githubusercontent.com/o/r/main/a.png", true),
            ("/o/renamed/raw/main/a.png", true),
            ("https://github.com/login?return_to=%2Fo%2Fr", false),
            ("/o/r/raw/main/../../../settings", false),
            (
                "https://media.githubusercontent.com/media/o/r/main/a.png",
                false,
            ),
            ("https://api.github.com/user", false),
            ("http://raw.githubusercontent.com/o/r/main/a.png", false),
        ] {
            let (out, seen) = hops_of(&get(raw), vec![(302, Some(location)), (200, None)]);
            assert_eq!(out.is_ok(), allowed, "{location}");
            assert_eq!(seen.len(), 1 + usize::from(allowed), "{location}");
            assert!(seen.iter().all(|(_, token, _)| token.is_none()));
        }
        for (last, sent) in [(raw, 4), ("https://api.github.com/user", 3)] {
            let answers = vec![
                (302, Some(raw)),
                (302, Some(raw)),
                (302, Some(last)),
                (200, None),
            ];
            let (out, seen) = hops_of(&get(raw), answers);
            assert_eq!((out.is_ok(), seen.len()), (sent == 4, sent), "{last}");
        }
    }

    #[test]
    fn an_attachment_redirects_to_its_file_without_the_token() {
        let (out, seen) = hops_of(&get(ATTACHMENT), vec![(302, Some(FILE)), (200, None)]);
        assert_eq!(out.unwrap().body, b"ok");
        assert_eq!(
            seen,
            [ATTACHMENT, FILE].map(|url| (url.to_string(), None, Method::Get))
        );
    }

    #[test]
    fn an_attachment_redirects_to_no_other_address() {
        let host = "github-production-user-asset-6210df.s3.amazonaws.com";
        for location in [
            "https://github.com/login?return_to=%2Fuser-attachments".to_string(),
            "https://api.github.com/user".to_string(),
            "https://github-production-release-asset-2e65be.s3.amazonaws.com/1/a.png".to_string(),
            format!("https://{host}.evil.example/1/a.png"),
            format!("https://{host}@evil.example/1/a.png"),
            format!("https://{host}:8443/1/a.png"),
            format!("http://{host}/1/a.png"),
        ] {
            let (out, seen) = hops_of(&get(ATTACHMENT), vec![(302, Some(&location))]);
            assert_eq!(out.unwrap_err().code, "fetch-refused", "{location}");
            assert_eq!(seen.len(), 1, "{location}");
        }
    }

    #[test]
    fn only_an_attachment_redirects_to_the_file_host_which_redirects_nowhere() {
        for start in IMAGES.into_iter().filter(|&url| url != ATTACHMENT) {
            let (out, seen) = hops_of(&get(start), vec![(302, Some(FILE))]);
            assert_eq!(out.unwrap_err().code, "fetch-refused", "{start}");
            assert_eq!(seen.len(), 1, "{start}");
        }
        for last in [FILE, "/1/b.png", ATTACHMENT, IMAGES[2]] {
            let answers = vec![(302, Some(FILE)), (302, Some(last))];
            let (out, seen) = hops_of(&get(ATTACHMENT), answers);
            assert_eq!(out.unwrap_err().code, "fetch-refused", "{last}");
            assert_eq!(seen.len(), 2, "{last}");
        }
    }

    #[test]
    fn no_error_names_the_signature_of_an_attachment() {
        let outside = FILE.replace("user-asset", "other-asset");
        for answers in [
            vec![(302, Some(outside.as_str()))],
            vec![(302, Some(FILE)), (302, None)],
            vec![(302, Some(FILE)), (302, Some("b.png?X-Amz-Signature=NEW"))],
            vec![(302, Some(FILE)), (302, Some(FILE))],
        ] {
            let (out, _) = hops_of(&get(ATTACHMENT), answers);
            let err = out.unwrap_err();
            assert!(err.reason.contains("c36722df"), "{err}");
            assert!(!err.reason.contains("X-Amz"), "{err}");
        }
        let hop = |timeout| super::Hop {
            method: Method::Get,
            accept: Accept::Any,
            url: FILE,
            token: None,
            body: None,
            timeout,
        };
        let closed = Wire::closed().net(Net::new(None, Vec::new()));
        let failed = closed.send(&hop(REQUEST_TIMEOUT)).err().unwrap();
        let start = Instant::now();
        let late = follow(
            &get(ATTACHMENT),
            None,
            start + REQUEST_TIMEOUT / 100,
            |_| {
                std::thread::sleep(REQUEST_TIMEOUT / 50);
                Ok(Raw {
                    status: 302,
                    location: Some(FILE.to_string()),
                    body: Vec::new(),
                    rate: Rate::default(),
                })
            },
        )
        .unwrap_err();
        assert_eq!(late.code, "fetch-timeout");
        for err in [failed, late] {
            assert!(err.reason.contains("c36722df"), "{err}");
            assert!(!err.reason.contains("X-Amz"), "{err}");
        }
    }

    #[test]
    fn no_error_names_the_query_of_an_image_address() {
        let secret = "SYNTHETIC4RAW";
        let signed = format!("https://raw.githubusercontent.com/o/r/main/a.png?token={secret}");
        let raw = "https://github.com/o/r/raw/main/a.png";
        let outside = format!("https://outside.example/a.png?token={secret}");
        let plain = signed.replace("https", "http");
        let loops = vec![(302, Some(signed.as_str())); MAX_REDIRECTS + 1];
        for (start, answers) in [
            (raw, vec![(302, Some(signed.as_str())), (302, None)]),
            (
                raw,
                vec![(302, Some(signed.as_str())), (302, Some("?token=x"))],
            ),
            (raw, vec![(302, Some(outside.as_str()))]),
            (raw, vec![(302, Some(plain.as_str()))]),
            (raw, loops.clone()),
            (&signed, vec![(302, None)]),
            (&signed, vec![(302, Some(outside.as_str()))]),
            (&signed, loops),
        ] {
            let (out, _) = hops_of(&get(start), answers);
            let err = out.unwrap_err();
            assert!(err.reason.contains("a.png"), "{err}");
            assert!(!err.reason.contains("token"), "{err}");
        }
        let late = follow(&get(&signed), None, Instant::now(), |_| unreachable!()).unwrap_err();
        let closed = Wire::closed()
            .net(Net::new(None, Vec::new()))
            .fetch(&get(&signed))
            .unwrap_err();
        for err in [late, closed] {
            assert!(err.reason.contains("a.png"), "{err}");
            assert!(!err.reason.contains(secret), "{err}");
        }
    }

    #[derive(Clone, Debug, Default)]
    struct Wire {
        heads: Arc<Mutex<Vec<String>>>,
        closed: bool,
    }

    #[derive(Debug)]
    struct Line {
        wire: Wire,
        buffers: LazyBuffers,
    }

    impl Transport for Line {
        fn buffers(&mut self) -> &mut dyn Buffers {
            &mut self.buffers
        }

        fn transmit_output(&mut self, amount: usize, _: NextTimeout) -> Result<(), ureq::Error> {
            let sent = String::from_utf8_lossy(&self.buffers.output()[..amount]).to_lowercase();
            self.wire.heads.lock().unwrap().push(sent);
            Ok(())
        }

        fn await_input(&mut self, _: NextTimeout) -> Result<bool, ureq::Error> {
            if self.wire.closed {
                return Err(ureq::Error::ConnectionFailed);
            }
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
            self.buffers.input_append_buf()[..answer.len()].copy_from_slice(answer);
            self.buffers.input_appended(answer.len());
            Ok(true)
        }

        fn is_open(&mut self) -> bool {
            false
        }

        fn is_tls(&self) -> bool {
            true
        }
    }

    impl Connector<()> for Wire {
        type Out = Line;

        fn connect(
            &self,
            _: &ConnectionDetails,
            _: Option<()>,
        ) -> Result<Option<Line>, ureq::Error> {
            Ok(Some(Line {
                wire: self.clone(),
                buffers: LazyBuffers::new(1024, 4096),
            }))
        }
    }

    #[derive(Debug)]
    struct Nowhere;

    impl Resolver for Nowhere {
        fn resolve(
            &self,
            _: &Uri,
            _: &Config,
            _: NextTimeout,
        ) -> Result<ResolvedSocketAddrs, ureq::Error> {
            let mut addrs = self.empty();
            addrs.push("192.0.2.1:443".parse().unwrap());
            Ok(addrs)
        }
    }

    impl Wire {
        fn closed() -> Wire {
            Wire {
                closed: true,
                ..Wire::default()
            }
        }

        fn net(&self, mut net: Net) -> Net {
            let config = net.agent.config().clone();
            net.agent = Agent::with_parts(config, self.clone(), Nowhere);
            net
        }
    }

    const IN_ENVIRONMENT: &str = "secret-in-the-environment";

    #[test]
    fn no_image_host_gets_an_authorization_header() {
        if std::env::var("GH_TOKEN").as_deref() != Ok(IN_ENVIRONMENT) {
            let name = "tests::no_image_host_gets_an_authorization_header";
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([name, "--exact"])
                .env("GH_TOKEN", IN_ENVIRONMENT)
                .output()
                .unwrap();
            let report = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success(), "{report}");
            assert!(report.contains("1 passed"), "{report}");
            return;
        }
        let wire = Wire::default();
        let net = wire.net(Net::from_env());
        for url in IMAGES {
            assert_eq!(net.fetch(&get(url)).unwrap().body, b"ok", "{url}");
            let head = wire.heads.lock().unwrap().drain(..).collect::<String>();
            let host = url.split('/').nth(2).unwrap();
            assert!(head.contains(&format!("host: {host}\r\n")), "{head}");
            assert!(!head.contains("authorization"), "{head}");
            assert!(!head.contains(IN_ENVIRONMENT), "{head}");
        }
        net.fetch(&get("https://api.github.com/user")).unwrap();
        let head = wire.heads.lock().unwrap().concat();
        let sent = format!("authorization: bearer {IN_ENVIRONMENT}\r\n");
        assert!(head.contains(&sent), "{head}");
    }

    #[test]
    fn an_address_that_climbs_out_of_a_repository_gets_no_token() {
        let api = "https://api.github.com";
        for path in [
            "/repos/o/r/contents/../../../user",
            "/repos/o/r/contents/%2e%2e/%2E%2e/%2e%2E/octocat/Hello-World/contents/README",
            "/repos/o/r/contents/.%2e/a",
            "/repos/o/r/contents/..%2f..%2Fuser",
            "/repos/o/r/contents/..%5c..%5Cuser",
            "/repos/o/r/contents/..\\user",
            "/repos/o/r/contents/%252e%252e/user",
            "/repos/o/r/contents/./a",
            "/repos/o/r/contents/..?ref=main",
            "/repos/o/r/contents/..#a",
        ] {
            assert!(!sends_token(&format!("{api}{path}")), "{path}");
        }
        let deep = format!("{api}/repos/o/r/contents/a%{}b.png", "25".repeat(30_000));
        assert!(!sends_token(&deep));
        for path in [
            "/markdown",
            "/repos/o/r/contents/.github/a..b/...?ref=a/../b",
            "/repos/o/r.js/contents/a%20b%2520/%E6%A0%B8.md?ref=v1.0..2",
            "/repos/o/r/contents/100%252525.png",
        ] {
            assert!(sends_token(&format!("{api}{path}")), "{path}");
        }
        let (_, seen) = hops(vec![
            (
                307,
                Some("https://api.github.com/repos/o/r/contents/%2e%2e/b"),
            ),
            (200, None),
        ]);
        assert_eq!(seen[0].1.as_deref(), Some("secret"));
        assert_eq!(seen[1].1, None);
    }

    type Hop = (String, Option<String>, Method);

    fn hops(answers: Vec<(u16, Option<&str>)>) -> (Result<Response, FetchError>, Vec<Hop>) {
        let markdown = Request {
            method: Method::Post,
            url: "https://api.github.com/markdown".to_string(),
            body: Some(b"{}".to_vec()),
            accept: Accept::Json,
        };
        hops_of(&markdown, answers)
    }

    fn hops_of(
        request: &Request,
        answers: Vec<(u16, Option<&str>)>,
    ) -> (Result<Response, FetchError>, Vec<Hop>) {
        let mut seen = Vec::new();
        let mut answers = answers.into_iter();
        let out = follow(
            request,
            Some("secret"),
            Instant::now() + TOTAL_TIMEOUT,
            |hop| {
                seen.push((
                    hop.url.to_string(),
                    hop.token.map(str::to_string),
                    hop.method,
                ));
                let (status, location) = answers.next().expect("an answer per hop");
                Ok(Raw {
                    status,
                    location: location.map(str::to_string),
                    body: b"ok".to_vec(),
                    rate: Rate::default(),
                })
            },
        );
        (out, seen)
    }

    #[test]
    fn the_token_goes_only_to_the_api_host_also_after_a_redirect() {
        let (out, seen) = hops(vec![
            (302, Some("https://evil.example/steal")),
            (307, Some("/again")),
            (200, None),
        ]);
        assert_eq!(out.unwrap().status, 200);
        assert_eq!(seen[0].1.as_deref(), Some("secret"));
        assert_eq!(
            seen[1],
            ("https://evil.example/steal".to_string(), None, Method::Get)
        );
        assert_eq!(seen[2].0, "https://evil.example/again");
        assert_eq!(seen[2].1, None);
    }

    #[test]
    fn a_redirect_takes_the_text_of_a_draft_to_no_other_host() {
        let sent = |status, location: &str| {
            let draft = Request {
                method: Method::Post,
                url: "https://api.github.com/markdown".to_string(),
                body: Some(b"UNSENT".to_vec()),
                accept: Accept::Json,
            };
            let mut seen = Vec::new();
            let out = follow(&draft, None, Instant::now() + TOTAL_TIMEOUT, |hop| {
                seen.push((hop.url.to_string(), hop.body.map(<[u8]>::to_vec)));
                Ok(Raw {
                    status: if seen.len() == 1 { status } else { 200 },
                    location: Some(location.to_string()),
                    body: Vec::new(),
                    rate: Rate::default(),
                })
            });
            assert_eq!(seen[0].1.as_deref(), Some(&b"UNSENT"[..]));
            (out.map(|r| r.status).map_err(|e| e.code), seen.split_off(1))
        };
        let api = "https://api.github.com/markdown/raw";
        let others = [
            "https://evil.example/x",
            "https://github.com/x",
            "https://raw.githubusercontent.com/x",
            "https://api.github.com.evil.example/x",
            "//evil.example/x",
        ];
        for status in [301, 302, 303] {
            for location in [api, others[0]] {
                let gone = vec![(location.to_string(), None)];
                assert_eq!(sent(status, location), (Ok(200), gone), "{status}");
            }
        }
        for status in [307, 308] {
            for location in [api, "/markdown/raw"] {
                let kept = vec![(api.to_string(), Some(b"UNSENT".to_vec()))];
                assert_eq!(sent(status, location), (Ok(200), kept), "{status}");
            }
            for location in others {
                let refused = (Err("fetch-refused"), Vec::new());
                assert_eq!(sent(status, location), refused, "{status} {location}");
            }
        }
    }

    #[test]
    fn a_moved_file_keeps_the_token_only_for_the_same_path() {
        let asked = Request {
            method: Method::Get,
            url: "https://api.github.com/repos/o/r/contents/docs/a%20b.md?ref=main".to_string(),
            body: None,
            accept: Accept::Raw,
        };
        for (location, token) in [
            (
                "https://api.github.com/repositories/211666/contents/docs/a%20b.md?ref=main",
                true,
            ),
            ("/repositories/211666/contents/docs/a%20b.md?ref=main", true),
            (
                "https://api.github.com/repositories/211666/contents/docs/a%20b.md?ref=dev",
                false,
            ),
            (
                "https://api.github.com/repositories/211666/contents/secret.md?ref=main",
                false,
            ),
            (
                "https://api.github.com/repos/o/other/contents/docs/a%20b.md?ref=main",
                false,
            ),
            ("https://api.github.com/user/repos", false),
            (
                "https://api.github.com/repositories/1/contents/../../user?ref=main",
                false,
            ),
            (
                "https://raw.githubusercontent.com/o/r/main/docs/a%20b.md",
                false,
            ),
        ] {
            let (_, seen) = hops_of(&asked, vec![(302, Some(location)), (200, None)]);
            let tokens: Vec<bool> = seen.iter().map(|(_, token, _)| token.is_some()).collect();
            assert_eq!(tokens, [true, token], "{location}");
        }
    }

    #[test]
    fn a_moved_file_without_a_ref_keeps_the_token_only_without_a_ref() {
        let asked = Request {
            method: Method::Get,
            url: "https://api.github.com/repos/o/r/contents/docs/b.png".to_string(),
            body: None,
            accept: Accept::Raw,
        };
        for (location, token) in [
            ("/repositories/211666/contents/docs/b.png", true),
            ("/repositories/211666/contents/docs/b.png?ref=dev", false),
            ("/repositories/211666/contents/docs/c.png", false),
            ("/user", false),
        ] {
            let (_, seen) = hops_of(&asked, vec![(302, Some(location)), (200, None)]);
            let tokens: Vec<bool> = seen.iter().map(|(_, token, _)| token.is_some()).collect();
            assert_eq!(tokens, [true, token], "{location}");
        }
    }

    #[test]
    fn redirects_stop_after_three_and_never_downgrade_to_http() {
        let loop_ = vec![(302, Some("https://api.github.com/x")); 4];
        let (out, seen) = hops(loop_);
        assert_eq!(out.unwrap_err().code, "fetch-redirect");
        assert_eq!(seen.len(), MAX_REDIRECTS + 1);
        let (out, seen) = hops(vec![(301, Some("http://api.github.com/x"))]);
        assert_eq!(out.unwrap_err().code, "fetch-refused");
        assert_eq!(seen.len(), 1);
    }

    fn plain_http(token: Option<&str>, allow: Vec<IpAddr>) -> Net {
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .build();
        Net::with_config(config, token.map(str::to_string), allow)
    }

    fn serve(answer: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/u/63877413?v=4&size=48",
            listener.local_addr().unwrap()
        );
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            while reader.read_line(&mut head).unwrap() > 2 && !head.ends_with("\r\n\r\n") {}
            let mut stream = stream;
            stream.write_all(answer.as_bytes()).unwrap();
            head
        });
        (url, server)
    }

    fn avatars_at(listener: &TcpListener, allow: Vec<IpAddr>) -> Net {
        let mut net = plain_http(Some("secret"), allow);
        net.avatars = format!("http://{}/", listener.local_addr().unwrap());
        net
    }

    fn avatar(net: &Net, timeout: Duration) -> Result<Response, FetchError> {
        let request = Request {
            method: Method::Get,
            url: format!("{AVATARS}u/63877413?v=4&size=48"),
            body: None,
            accept: Accept::Any,
        };
        follow(&request, net.token.as_deref(), net.deadline, |hop| {
            let url = hop.url.replace(AVATARS, &net.avatars);
            net.send(&super::Hop {
                url: &url,
                timeout,
                ..*hop
            })
        })
    }

    fn answer(mut stream: TcpStream) -> String {
        let mut head = String::new();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        while reader.read_line(&mut head).unwrap() > 2 {}
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .unwrap();
        head
    }

    fn silent(stream: &TcpStream) -> bool {
        stream.set_nonblocking(true).unwrap();
        let read = stream.peek(&mut [0]);
        stream.set_nonblocking(false).unwrap();
        read.is_err_and(|e| e.kind() == ErrorKind::WouldBlock)
    }

    fn nobody_connected(listener: &TcpListener) -> bool {
        listener.set_nonblocking(true).unwrap();
        listener
            .accept()
            .is_err_and(|e| e.kind() == ErrorKind::WouldBlock)
    }

    #[test]
    fn the_avatar_host_gets_one_silent_connection_and_never_the_token() {
        type Ask = fn(&Net) -> Vec<u8>;
        let asks: [Ask; 2] = [
            |net| avatar(net, REQUEST_TIMEOUT).unwrap().body,
            |net| {
                let url = format!("{}u/63877413?v=4&size=48", net.avatars);
                net.send(&super::Hop {
                    method: Method::Get,
                    accept: Accept::Any,
                    url: &url,
                    token: Some("secret"),
                    body: None,
                    timeout: REQUEST_TIMEOUT,
                })
                .unwrap()
                .body
            },
        ];
        for ask in asks {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let net = avatars_at(&listener, vec![Ipv4Addr::LOCALHOST.into()]);
            net.connect_early().unwrap().join().unwrap();
            let (stream, _) = listener.accept().unwrap();
            assert!(silent(&stream));
            let server = std::thread::spawn(move || answer(stream));
            assert_eq!(ask(&net), b"ok");
            let head = server.join().unwrap().to_ascii_lowercase();
            assert!(
                head.starts_with("get /u/63877413?v=4&size=48 http/1.1"),
                "{head}"
            );
            assert!(!head.contains("authorization"), "{head}");
            assert!(!head.contains("secret"), "{head}");
            assert!(nobody_connected(&listener));
        }
    }

    #[test]
    fn a_private_avatar_address_gets_no_early_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let net = avatars_at(&listener, Vec::new());
        net.connect_early().unwrap().join().unwrap();
        assert!(nobody_connected(&listener));
        let refused = avatar(&net, REQUEST_TIMEOUT).unwrap_err();
        assert_eq!(refused.code, "fetch-refused");
    }

    #[test]
    fn the_early_connection_carries_no_request_for_another_host() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let net = avatars_at(&listener, vec![Ipv4Addr::LOCALHOST.into()]);
        net.connect_early().unwrap().join().unwrap();
        let (url, api) = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_string());
        net.send(&super::Hop {
            method: Method::Get,
            accept: Accept::Json,
            url: &url,
            token: Some("secret"),
            body: None,
            timeout: REQUEST_TIMEOUT,
        })
        .unwrap();
        assert!(api.join().unwrap().contains("Bearer secret"));
        assert!(silent(&listener.accept().unwrap().0));
    }

    #[test]
    fn a_closed_or_silent_early_connection_is_replaced_by_a_new_one() {
        for silent in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let net = avatars_at(&listener, vec![Ipv4Addr::LOCALHOST.into()]);
            net.connect_early().unwrap().join().unwrap();
            let (early, _) = listener.accept().unwrap();
            let held = silent.then_some(early);
            let server = std::thread::spawn(move || answer(listener.accept().unwrap().0));
            let avatar = avatar(&net, REQUEST_TIMEOUT).map(|r| r.body);
            assert_eq!(avatar, Ok(b"ok".to_vec()), "silent: {silent}");
            server.join().unwrap();
            drop(held);
        }
    }

    #[test]
    fn a_failed_avatar_gives_the_same_error_with_and_without_the_early_connection() {
        let mute = TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = TcpListener::bind("127.0.0.1:0").unwrap();
        let local = vec![Ipv4Addr::LOCALHOST.into()];
        let nets =
            [&mute, &gone].map(|listener| [(); 2].map(|()| avatars_at(listener, local.clone())));
        drop(gone);
        for [early, late] in nets {
            early.connect_early().unwrap().join().unwrap();
            let [early, late] =
                [early, late].map(|net| avatar(&net, Duration::from_millis(300)).unwrap_err());
            assert_eq!(early, late);
        }
    }

    fn accept_header(head: &str) -> Vec<&str> {
        head.lines()
            .filter_map(|l| l.split_once(':'))
            .filter(|(name, _)| name.eq_ignore_ascii_case("accept"))
            .map(|(_, value)| value.trim())
            .collect()
    }

    #[test]
    fn the_accept_header_on_the_wire_follows_the_request() {
        for (accept, media_type) in [
            (Accept::Json, "application/vnd.github+json"),
            (Accept::Html, "application/vnd.github.html+json"),
            (Accept::Raw, "application/vnd.github.raw+json"),
            (Accept::Any, "*/*"),
        ] {
            let (url, server) = serve(
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string(),
            );
            let net = plain_http(None, vec![Ipv4Addr::LOCALHOST.into()]);
            let raw = net
                .send(&super::Hop {
                    method: Method::Get,
                    accept,
                    url: &url,
                    token: None,
                    body: None,
                    timeout: REQUEST_TIMEOUT,
                })
                .unwrap();
            assert_eq!(raw.body, b"ok");
            assert_eq!(accept_header(&server.join().unwrap()), [media_type]);
        }
    }

    #[test]
    fn rate_headers_reach_the_response_and_malformed_values_are_none() {
        for (headers, rate) in [
            (
                "X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 1796357174\r\nRetry-After: 30\r\n",
                Rate {
                    remaining: Some(0),
                    reset: Some(1796357174),
                    retry_after: Some(30),
                },
            ),
            (
                "X-RateLimit-Remaining: -1\r\nX-RateLimit-Reset: soon\r\nRetry-After: Wed, 21 Oct 2026 07:28:00 GMT\r\n",
                Rate::default(),
            ),
            ("", Rate::default()),
        ] {
            let answer = format!(
                "HTTP/1.1 403 Forbidden\r\n{headers}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            let (url, server) = serve(answer);
            let raw = plain_http(None, vec![Ipv4Addr::LOCALHOST.into()])
                .send(&super::Hop {
                    method: Method::Get,
                    accept: Accept::Json,
                    url: &url,
                    token: None,
                    body: None,
                    timeout: REQUEST_TIMEOUT,
                })
                .unwrap();
            server.join().unwrap();
            assert_eq!((raw.status, raw.rate), (403, rate), "{headers}");
        }
    }

    #[test]
    fn parallel_keeps_the_order_and_runs_at_most_the_workers_at_once() {
        let running = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        let items: Vec<usize> = (0..40).collect();
        let out = parallel(&items, WORKERS, |&i| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            running.fetch_sub(1, Ordering::SeqCst);
            i * 2
        });
        assert_eq!(out, items.iter().map(|i| i * 2).collect::<Vec<_>>());
        let most = most.load(Ordering::SeqCst);
        assert!(most > 1 && most <= WORKERS, "{most} at once");
    }

    #[test]
    fn github_s_api_gets_at_most_six_requests_at_once() {
        let request = |url: &str| Request {
            method: Method::Get,
            url: url.to_string(),
            body: None,
            accept: Accept::Json,
        };
        let image = request("https://camo.githubusercontent.com/a");
        let api = request("https://api.github.com/user");
        assert_eq!(workers(&vec![image.clone(); 20]), WORKERS);
        assert_eq!(workers(&[vec![image; 20], vec![api; 20]].concat()), 6);
    }

    #[test]
    fn the_token_is_never_sent_to_lookalike_hosts() {
        for url in [
            "https://api.github.com.evil.example/",
            "https://evil.example/api.github.com",
            "https://avatars.githubusercontent.com/u/1",
            "http://api.github.com/",
        ] {
            assert!(!sends_token(url), "{url}");
        }
        assert!(sends_token("https://API.github.com/user"));
    }
}
