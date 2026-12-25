use crate::media::{addresses, with_own_media, MEDIA_REQUESTS};
use crate::model::{BodyPage, Html, MarkdownSurface, Origin};
use crate::path::percent_encoded;
use crate::url::{named_today, posted, rate_limited, renamed, segments, Repo};
use crate::{
    checked, get_request, Accept, Answer, Cache, Clock, Fetch, LinkRefusal, Policy, RepoPath,
    Request, ResolveError, Resolved, Session, API,
};
use sosie_core::Limits;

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

    fn contents(&self, repo: &Repo, path: &RepoPath) -> String {
        format!(
            "{API}/repos/{repo}/contents/{}?ref={}",
            path.encoded(),
            percent_encoded(&self.reference)
        )
    }

    fn image(&self, repo: &Repo, address: &str) -> Option<Request> {
        let first = address.split(['/', '?', '#']).next()?;
        let path = self
            .path
            .resolve(address)
            .filter(|_| !first.contains(':'))?;
        Some(get_request(self.contents(repo, &path), Accept::Raw))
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
    let session = Session::new(fetch, cache, Policy::Link { cap: CALLS, clock });
    let (repo, url, response) = named_today(&session, &target.repo)?;
    rate_limited(&response, 1, url, clock)?;
    let mut warnings = Vec::new();
    renamed(&target.repo, &repo, &mut warnings);
    let url = target.contents(&repo, &target.path);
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
    let own = |address: &str| target.image(&repo, address);
    let urls = addresses(&resolved);
    let images = urls.iter().filter_map(|url| own(url)).count();
    rate_limited(&response, images.min(MEDIA_REQUESTS) as u64, url, clock)?;
    checked(with_own_media(resolved, urls, fetch, cache, &own))
}
