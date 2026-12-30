use crate::media::{addresses, with_own_media, MEDIA_REQUESTS, MEDIA_STOP_BYTES};
use crate::model::{BodyPage, Html, MarkdownSurface, Origin};
use crate::path::percent_encoded;
use crate::url::{named_today, posted, rate_limited, renamed, segments, Repo};
use crate::{
    checked, get_request, Accept, Answer, Cache, Clock, Fetch, LinkRefusal, RepoPath, Request,
    ResolveError, Resolved, Response, Session, API,
};
use sosie_core::Limits;
use std::collections::HashMap;

const CALLS: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTarget {
    pub repo: Repo,
    pub reference: String,
    pub path: RepoPath,
    pub guessed: bool,
}

fn unsupported(reason: String) -> ResolveError {
    ResolveError::Link {
        refusal: LinkRefusal::UrlUnsupported,
        reason,
    }
}

impl FileTarget {
    pub fn parse(link: &str, reference: Option<&str>) -> Option<Result<FileTarget, ResolveError>> {
        let segments = segments(link.trim())?;
        let (repo, rest) = match segments.as_slice() {
            [owner, name, page, rest @ ..] if page == "blob" => (Repo::new(owner, name)?, rest),
            _ => return None,
        };
        let (prefix, first) = match rest {
            [refs, kind, first, ..]
                if refs == "refs" && ["heads", "tags"].contains(&kind.as_str()) =>
            {
                (format!("refs/{kind}/"), Some(first))
            }
            _ => (String::new(), rest.first()),
        };
        let whole = match reference {
            Some(r) if r.starts_with(&prefix) => r.to_string(),
            Some(r) => format!("{prefix}{r}"),
            None => first.map(|r| format!("{prefix}{r}")).unwrap_or_default(),
        };
        let named = rest.join("/");
        let path = named
            .strip_prefix(&whole)
            .filter(|path| !whole.is_empty() && (path.is_empty() || path.starts_with('/')));
        let Some(path) = path else {
            return Some(Err(unsupported(match reference {
                Some(r) => format!("{link:?} does not name the ref {r:?} after /blob/"),
                None => format!("{link:?} names no ref after /blob/"),
            })));
        };
        Some(match RepoPath::parse(path) {
            Some(path) => Ok(FileTarget {
                repo,
                reference: whole,
                guessed: reference.is_none() && path.has_folder(),
                path,
            }),
            None => Err(unsupported(format!(
                "{link:?} names no file of {repo}: a path holds no .., no backslash and no control character"
            ))),
        })
    }
}

pub(crate) struct Place<'a> {
    pub(crate) repo: &'a Repo,
    pub(crate) reference: Option<&'a str>,
    pub(crate) path: &'a RepoPath,
}

impl Place<'_> {
    fn contents(&self, path: &RepoPath) -> String {
        let url = format!("{API}/repos/{}/contents/{}", self.repo, path.encoded());
        match self.reference {
            Some(reference) => format!("{url}?ref={}", percent_encoded(reference)),
            None => url,
        }
    }

    fn image(&self, address: &str) -> Option<RepoPath> {
        let first = address.split(['/', '?', '#']).next()?;
        self.path.resolve(address).filter(|_| !first.contains(':'))
    }

    pub(crate) fn with_images(
        &self,
        resolved: Resolved,
        (url, response): (String, &Response),
        on_disk: &dyn Fn(&RepoPath) -> Option<Vec<u8>>,
        fetch: &dyn Fetch,
        cache: &dyn Cache,
        clock: &dyn Clock,
    ) -> Result<Resolved, ResolveError> {
        let own = |address: &str| {
            let path = self.image(address)?;
            Some(get_request(self.contents(&path), Accept::Raw))
        };
        let urls = addresses(&resolved);
        let mut local = HashMap::new();
        let mut read = 0;
        for (url, path) in urls.iter().filter_map(|url| Some((url, self.image(url)?))) {
            if read >= MEDIA_STOP_BYTES || local.len() == MEDIA_REQUESTS {
                break;
            }
            if let Some(bytes) = on_disk(&path) {
                read += bytes.len();
                local.insert(url.clone(), bytes);
            }
        }
        let asked = urls.iter().filter(|url| !local.contains_key(*url));
        let images = asked.filter_map(|url| own(url)).count();
        rate_limited(response, images.min(MEDIA_REQUESTS) as u64, url, clock)?;
        checked(with_own_media(resolved, urls, &local, fetch, cache, &own))
    }
}

fn article(answer: &str) -> Option<&str> {
    let (_, inner) = answer.strip_prefix("<div id=\"file\"")?.split_once('>')?;
    let (_, inner) = inner
        .strip_prefix("<article class=\"markdown-body")?
        .split_once('>')?;
    inner.trim_end().strip_suffix("</article></div>")
}

pub fn resolve_file(
    target: &FileTarget,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    let start = clock.millis();
    let session = Session::new(fetch, cache, clock, Some(CALLS));
    let (repo, url, response) = named_today(&session, &target.repo)?;
    rate_limited(&response, 1, url, clock)?;
    let mut warnings = Vec::new();
    renamed(&target.repo, &repo, &mut warnings);
    let place = Place {
        repo: &repo,
        reference: Some(&target.reference),
        path: &target.path,
    };
    let url = place.contents(&target.path);
    let response = session
        .fetch(url.clone(), Accept::Html)
        .map_err(|e| match e {
            ResolveError::Answered {
                answer: Answer::NotFoundOrPrivate,
                ..
            } => ResolveError::NoFile(target.clone()),
            e => e,
        })?;
    let answer = std::str::from_utf8(&response.body).map_err(|e| ResolveError::Answer {
        url: url.clone(),
        reason: e.to_string(),
    })?;
    let html = article(answer).ok_or_else(|| {
        unsupported(format!(
            "{} in {repo} is a folder or a file that GitHub shows as source",
            target.path
        ))
    })?;
    Limits::default().html(html).map_err(ResolveError::Limit)?;
    let resolved = Resolved::Markdown(MarkdownSurface {
        page: Some(BodyPage::File),
        now: Some(clock.now().to_string()),
        body: Html {
            html: html.to_string(),
            origin: Origin::Posted,
        },
        resolve: Some(posted(&session, clock, start, &repo, warnings)),
        media: Default::default(),
    });
    place.with_images(resolved, (url, &response), &|_| None, fetch, cache, clock)
}
