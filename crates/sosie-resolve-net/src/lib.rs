#![forbid(unsafe_code)]

use sosie_resolve::media::{is_media, redact};
use sosie_resolve::{Accept, Fetch, FetchError, Method, Rate, Request, Response};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::Agent;

pub const API_HOST: &str = "api.github.com";
pub const MAX_REDIRECTS: usize = 3;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY: u64 = 16 << 20;
pub const WORKERS: usize = 8;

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
    check_url(url).is_ok_and(|host| host == API_HOST)
}

#[derive(Debug)]
struct PolicyResolver {
    allow: Vec<IpAddr>,
    refusal: Arc<Mutex<Option<Refusal>>>,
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
        if let Err(refusal) = check_addresses(host, &addrs, &self.allow) {
            if let Ok(mut slot) = self.refusal.lock() {
                *slot = Some(refusal);
            }
            return Err(ureq::Error::HostNotFound);
        }
        Ok(addrs)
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
    let refused = |r: Refusal| FetchError {
        code: "fetch-refused",
        reason: r.0,
    };
    let media = is_media(&request.url);
    let api = check_url(&request.url).is_ok_and(|host| host == API_HOST);
    let mut url = request.url.clone();
    let mut method = request.method;
    let mut body = request.body.clone();
    for hop in 0..=MAX_REDIRECTS {
        if media && !is_media(&url) {
            return Err(refused(Refusal(format!(
                "{} redirects outside the image hosts",
                redact(&request.url)
            ))));
        }
        let host = check_url(&url).map_err(refused)?;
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
            token: token.filter(|_| api && host == API_HOST),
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
        let next = resolve_location(&url, &location).map_err(refused)?;
        if raw.status == 303 || (method == Method::Post && matches!(raw.status, 301 | 302)) {
            method = Method::Get;
            body = None;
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
    token: Option<String>,
    deadline: Instant,
    refusal: Arc<Mutex<Option<Refusal>>>,
    user_agent: String,
}

impl Net {
    pub fn new(token: Option<String>, allow: Vec<IpAddr>) -> Net {
        let refusal = Arc::new(Mutex::new(None));
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .https_only(true)
            .proxy(None)
            .build();
        let agent = Agent::with_parts(
            config,
            DefaultConnector::new(),
            PolicyResolver {
                allow,
                refusal: refusal.clone(),
            },
        );
        Net {
            agent,
            token: token.filter(|t| !t.is_empty()),
            deadline: Instant::now() + TOTAL_TIMEOUT,
            refusal,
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

    fn send(&self, hop: &Hop<'_>) -> Result<Raw, FetchError> {
        let fail = |e: ureq::Error| {
            let refused = self.refusal.lock().ok().and_then(|mut r| r.take());
            match refused {
                Some(r) => FetchError {
                    code: "fetch-refused",
                    reason: r.0,
                },
                None => FetchError {
                    code: "fetch-failed",
                    reason: format!("{}: {e}", redact(hop.url)),
                },
            }
        };
        let accept = hop.accept.media_type();
        let mut response = match (hop.method, hop.body) {
            (Method::Post, body) => {
                let mut b = self
                    .agent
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
                let mut b = self
                    .agent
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
        parallel(requests, WORKERS, |r| self.fetch(r))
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
        let (avatar, seen) = run("https://avatars.githubusercontent.com/u/1");
        assert_eq!(avatar.unwrap(), 200);
        assert!(seen.iter().all(|(_, token)| token.is_none()), "{seen:?}");
    }

    type Hop = (String, Option<String>, Method);

    fn hops(answers: Vec<(u16, Option<&str>)>) -> (Result<Response, FetchError>, Vec<Hop>) {
        let mut seen = Vec::new();
        let mut answers = answers.into_iter();
        let req = Request {
            method: Method::Post,
            url: "https://api.github.com/markdown".to_string(),
            body: Some(b"{}".to_vec()),
            accept: Accept::Json,
        };
        let out = follow(
            &req,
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
    fn redirects_stop_after_three_and_never_downgrade_to_http() {
        let loop_ = vec![(302, Some("https://api.github.com/x")); 4];
        let (out, seen) = hops(loop_);
        assert_eq!(out.unwrap_err().code, "fetch-redirect");
        assert_eq!(seen.len(), MAX_REDIRECTS + 1);
        let (out, seen) = hops(vec![(301, Some("http://api.github.com/x"))]);
        assert_eq!(out.unwrap_err().code, "fetch-refused");
        assert_eq!(seen.len(), 1);
    }

    fn plain_http(allow: IpAddr) -> Net {
        let refusal = Arc::new(Mutex::new(None));
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .build();
        Net {
            agent: Agent::with_parts(
                config,
                DefaultConnector::new(),
                PolicyResolver {
                    allow: vec![allow],
                    refusal: refusal.clone(),
                },
            ),
            token: None,
            deadline: Instant::now() + TOTAL_TIMEOUT,
            refusal,
            user_agent: "sosie/test".to_string(),
        }
    }

    fn serve(answer: String) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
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
            (Accept::Any, "*/*"),
        ] {
            let (url, server) = serve(
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string(),
            );
            let net = plain_http(Ipv4Addr::LOCALHOST.into());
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
            let raw = plain_http(Ipv4Addr::LOCALHOST.into())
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
