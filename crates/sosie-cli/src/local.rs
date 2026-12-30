use sosie_core::Limits;
use sosie_resolve::{Repo, RepoPath};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const GITHUB_HOSTS: [&str; 3] = ["github.com", "ssh.github.com", "www.github.com"];

const GIT: Allowance = Allowance {
    time: Duration::from_secs(10),
    bytes: 64 << 20,
};

type Refusal = &'static str;

#[derive(Clone, Copy)]
struct Allowance {
    time: Duration,
    bytes: u64,
}

pub struct LocalImages {
    named: Vec<Named>,
    tree: Option<Tree>,
    notes: RefCell<Vec<String>>,
}

struct Named {
    given: String,
    path: PathBuf,
    name: Option<String>,
    used: Cell<bool>,
}

struct Tree {
    root: PathBuf,
    real: PathBuf,
    repo: Repo,
    index: OnceCell<Result<HashSet<Vec<u8>>, Refusal>>,
    allowance: Allowance,
}

impl LocalImages {
    pub fn new(
        draft: Option<&Path>,
        repo: &Repo,
        named: &[&Path],
    ) -> Result<LocalImages, (String, Refusal)> {
        let named = named.iter().map(|path| {
            let given = quoted(path);
            Named::find(path).map_err(|refusal| (given, refusal))
        });
        Ok(LocalImages {
            named: named.collect::<Result<_, _>>()?,
            tree: draft.and_then(|draft| Tree::around(draft, repo)),
            notes: RefCell::new(Vec::new()),
        })
    }

    pub fn read(&self, path: &RepoPath) -> Option<Vec<u8>> {
        let name = path.to_string();
        let read = match self.named.iter().find(|named| named.is(&name)) {
            Some(named) => {
                named.used.set(true);
                contents(&named.path)
            }
            None => self.tree.as_ref()?.read(&name)?,
        };
        self.note(match read {
            Ok(_) => format!("sosie: local image: {name:?}"),
            Err(refusal) => format!("sosie: warning: local-image: {name:?}: {refusal}"),
        });
        read.ok()
    }

    fn note(&self, note: String) {
        let mut notes = self.notes.borrow_mut();
        if !notes.contains(&note) {
            notes.push(note);
        }
    }

    pub fn notes(self) -> Vec<String> {
        let unused = self.named.iter().filter(|named| !named.used.get());
        for named in unused {
            self.note(format!(
                "sosie: warning: local-image: {}: no image of the draft has this path",
                named.given
            ));
        }
        self.notes.into_inner()
    }
}

impl Named {
    fn find(path: &Path) -> Result<Named, Refusal> {
        regular(path)?;
        let missing = "is no file";
        let folder = folder_of(path).ok_or(missing)?;
        let own = folder.join(path.file_name().ok_or(missing)?);
        let name = root_of(&folder).and_then(|root| slashed(own.strip_prefix(root).ok()?));
        Ok(Named {
            given: quoted(path),
            path: own,
            name,
            used: Cell::new(false),
        })
    }

    fn is(&self, name: &str) -> bool {
        match &self.name {
            Some(own) => own == name,
            None => self.path.ends_with(name),
        }
    }
}

impl Tree {
    fn around(draft: &Path, repo: &Repo) -> Option<Tree> {
        let root = root_of(&folder_of(draft)?)?;
        Some(Tree {
            real: fs::canonicalize(&root).ok()?,
            root,
            repo: repo.clone(),
            index: OnceCell::new(),
            allowance: GIT,
        })
    }

    fn read(&self, name: &str) -> Option<Result<Vec<u8>, Refusal>> {
        let place = self.root.join(name);
        fs::symlink_metadata(&place).ok()?;
        let index = match self.index.get_or_init(|| self.index()) {
            Ok(index) => index,
            Err(refusal) => return Some(Err(refusal)),
        };
        let folders = name.match_indices('/').map(|(at, _)| &name[..at]);
        if !folders.chain([name]).any(|n| index.contains(n.as_bytes())) {
            return Some(Err(
                "is not in the Git index, so add it or name it with --local-image",
            ));
        }
        let real = fs::canonicalize(&place).ok()?;
        let Ok(inside) = real.strip_prefix(&self.real) else {
            return Some(Err("is a link out of the work tree"));
        };
        if !slashed(inside).is_some_and(|name| index.contains(name.as_bytes())) {
            return Some(Err("leads to a file that is not in the Git index"));
        }
        Some(contents(&real))
    }

    fn index(&self) -> Result<HashSet<Vec<u8>>, Refusal> {
        let unread = "is on the disk, but Git does not list the files of its work tree";
        let top = self.git(&["rev-parse", "--show-toplevel"]).ok_or(unread)?;
        let top = String::from_utf8(top).map_err(|_| unread)?;
        let top = top.trim_end_matches(['\r', '\n']);
        if fs::canonicalize(top).ok().as_ref() != Some(&self.real) {
            return Err(unread);
        }
        let remotes = self.git(&["remote", "-v"]).ok_or(unread)?;
        let repo = self.repo.to_string();
        let mut remotes = std::str::from_utf8(&remotes).map_err(|_| unread)?.lines();
        if !remotes.any(|line| {
            line.split_once('\t')
                .is_some_and(|(_, url)| names_on_github(url, &repo))
        }) {
            return Err("is on the disk, but no remote of its work tree is the --repo");
        }
        let files = self
            .git(&["ls-files", "-z", "--cached", "--sparse"])
            .ok_or(unread)?;
        Ok(files.split(|b| *b == 0).map(<[u8]>::to_vec).collect())
    }

    fn git(&self, args: &[&str]) -> Option<Vec<u8>> {
        let mut command = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        command
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "none")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .arg("-C")
            .arg(&self.root)
            .args(["-c", "core.fsmonitor=false"])
            .args(["-c", "sparse.expectFilesOutsideOfPatterns=true"])
            .args(args);
        output(&mut command, self.allowance)
    }
}

fn output(command: &mut Command, allowance: Allowance) -> Option<Vec<u8>> {
    let end = Instant::now() + allowance.time;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = out.take(allowance.bytes + 1).read_to_end(&mut bytes);
        let _ = send.send(read.is_ok().then_some(bytes));
    });
    let read = receive.recv_timeout(allowance.time).ok().flatten();
    let bytes = read.filter(|bytes| bytes.len() as u64 <= allowance.bytes);
    while bytes.is_some() && Instant::now() < end {
        if let Some(status) = child.try_wait().ok()? {
            return bytes.filter(|_| status.success());
        }
        thread::sleep(Duration::from_millis(1));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn quoted(path: &Path) -> String {
    format!("{:?}", path.display().to_string())
}

fn folder_of(file: &Path) -> Option<PathBuf> {
    let file = std::path::absolute(file).ok()?;
    let folder = file.parent()?;
    match cfg!(windows) {
        true => Some(folder.to_path_buf()),
        false => fs::canonicalize(folder).ok(),
    }
}

fn root_of(folder: &Path) -> Option<PathBuf> {
    folder
        .ancestors()
        .find(|dir| fs::symlink_metadata(dir.join(".git")).is_ok())
        .map(Path::to_path_buf)
}

fn slashed(path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

fn names_on_github(url: &str, repo: &str) -> bool {
    let url = url.split(' ').next().unwrap_or_default();
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/'),
        None => url.split_once(':'),
    }
    .unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    let path = path.trim_matches('/');
    GITHUB_HOSTS.iter().any(|h| h.eq_ignore_ascii_case(host))
        && path
            .strip_suffix(".git")
            .unwrap_or(path)
            .eq_ignore_ascii_case(repo)
}

fn regular(path: &Path) -> Result<(), Refusal> {
    let about = fs::metadata(path).map_err(|_| "is no file")?;
    if !about.is_file() {
        return Err("is no regular file");
    }
    if about.len() > Limits::default().max_media_bytes as u64 {
        return Err("is over the limit of 10 MiB for an image");
    }
    Ok(())
}

fn contents(path: &Path) -> Result<Vec<u8>, Refusal> {
    regular(path)?;
    let unread = "does not open";
    let limit = Limits::default().max_media_bytes;
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| unread)?;
    if bytes.len() > limit {
        return Err("is over the limit of 10 MiB for an image");
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static FOLDERS: AtomicU32 = AtomicU32::new(0);

    struct Disk(PathBuf);

    impl Drop for Disk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run(folder: &Path, program: &str, args: &[&str]) {
        let mut command = Command::new(program);
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            command.env_remove(name);
        }
        let out = command.current_dir(folder).args(args).output().unwrap();
        assert!(out.status.success(), "{program} {args:?}: {out:?}");
    }

    impl Disk {
        fn new() -> Disk {
            let n = FOLDERS.fetch_add(1, Ordering::Relaxed);
            let name = format!("sosie-local-{}-{n}", std::process::id());
            let disk = Disk(std::env::temp_dir().join(name));
            disk.write("private.png", "outside");
            disk.write("repo/docs/README.md", "Hi\n");
            disk.git(&["init", "-q"]);
            disk.git(&["remote", "add", "origin", "git@github.com:Octocat/Docs.git"]);
            disk
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn git(&self, args: &[&str]) {
            run(&self.0.join("repo"), "git", args);
        }

        fn commit(&self) {
            self.git(&["add", "."]);
            let me = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
            self.git(&[&me[..], &["commit", "--no-gpg-sign", "-qm", "Add"]].concat());
        }

        fn sparse(&self) {
            self.write("repo/a/a.png", "a");
            self.write("repo/b/b.png", "b");
            self.commit();
            let set = ["sparse-checkout", "set", "--cone", "--sparse-index"];
            self.git(&[&set[..], &["a", "docs"]].concat());
        }

        fn images(&self, named: &[&Path]) -> LocalImages {
            let draft = self.0.join("repo/docs/README.md");
            let repo = Repo::parse("octocat/docs").unwrap();
            LocalImages::new(Some(&draft), &repo, named).unwrap()
        }

        fn read(&self, name: &str) -> (Option<String>, Vec<String>) {
            read(self.images(&[]), name)
        }
    }

    fn read(images: LocalImages, name: &str) -> (Option<String>, Vec<String>) {
        let bytes = images.read(&RepoPath::parse(name).unwrap());
        (bytes.map(|b| String::from_utf8(b).unwrap()), images.notes())
    }

    fn drawn(name: &str, text: &str) -> (Option<String>, Vec<String>) {
        let note = format!("sosie: local image: {name:?}");
        (Some(text.to_string()), vec![note])
    }

    fn refused(name: &str, reason: &str) -> (Option<String>, Vec<String>) {
        let note = format!("sosie: warning: local-image: {name:?}: {reason}");
        (None, vec![note])
    }

    const UNTRACKED: &str = "is not in the Git index, so add it or name it with --local-image";
    const UNREAD: &str = "is on the disk, but Git does not list the files of its work tree";

    #[test]
    fn a_staged_image_is_read_as_it_is_on_the_disk() {
        let disk = Disk::new();
        disk.write("repo/docs/a b.png", "old");
        assert_eq!(
            disk.read("docs/a b.png"),
            refused("docs/a b.png", UNTRACKED)
        );
        disk.git(&["add", "docs/a b.png"]);
        disk.write("repo/docs/a b.png", "new");
        assert_eq!(disk.read("docs/a b.png"), drawn("docs/a b.png", "new"));
        assert_eq!(disk.read("docs/none.png"), (None, vec![]));
    }

    #[test]
    fn an_image_over_the_limit_is_refused() {
        let disk = Disk::new();
        let path = disk.write("repo/a.png", "a");
        disk.git(&["add", "a.png"]);
        let limit = Limits::default().max_media_bytes as u64;
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(limit + 1)
            .unwrap();
        let reason = "is over the limit of 10 MiB for an image";
        assert_eq!(disk.read("a.png"), refused("a.png", reason));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_leads_only_to_a_tracked_file_of_the_work_tree() {
        use std::os::unix::fs::symlink;
        let disk = Disk::new();
        let repo = disk.0.join("repo");
        disk.write("repo/.gitignore", "private/\n");
        disk.write("repo/private/passport.png", "passport");
        disk.write("repo/a.png", "a");
        symlink("a.png", repo.join("good.png")).unwrap();
        symlink("private/passport.png", repo.join("ignored.png")).unwrap();
        symlink("private", repo.join("folder")).unwrap();
        symlink("../private.png", repo.join("out.png")).unwrap();
        symlink("..", repo.join("up")).unwrap();
        symlink("none.png", repo.join("dangling.png")).unwrap();
        disk.git(&["add", "."]);
        symlink("a.png", repo.join("untracked.png")).unwrap();
        let outside = "is a link out of the work tree";
        let unlisted = "leads to a file that is not in the Git index";
        for ignore in ["private/\n", ""] {
            disk.write("repo/.gitignore", ignore);
            assert_eq!(disk.read("good.png"), drawn("good.png", "a"));
            for (name, reason) in [
                ("private/passport.png", UNTRACKED),
                ("untracked.png", UNTRACKED),
                ("ignored.png", unlisted),
                ("folder/passport.png", unlisted),
                ("out.png", outside),
                ("up/private.png", outside),
            ] {
                assert_eq!(disk.read(name), refused(name, reason), "{ignore:?}");
            }
            assert_eq!(disk.read("dangling.png"), (None, vec![]));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_in_place_of_an_image_is_not_opened() {
        let disk = Disk::new();
        let path = disk.write("repo/a.png", "a");
        disk.git(&["add", "a.png"]);
        fs::remove_file(&path).unwrap();
        run(&disk.0, "mkfifo", &["repo/a.png"]);
        assert_eq!(disk.read("a.png"), refused("a.png", "is no regular file"));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_in_the_config_of_the_repository_does_not_run() {
        use std::os::unix::fs::PermissionsExt;
        let disk = Disk::new();
        let ran = disk.0.join("ran");
        let hook = disk.write("hook", &format!("#!/bin/sh\ntouch '{}'\n", ran.display()));
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        disk.write("repo/a.png", "a");
        disk.git(&["add", "a.png"]);
        disk.git(&["config", "core.fsmonitor", hook.to_str().unwrap()]);
        assert_eq!(disk.read("a.png"), drawn("a.png", "a"));
        assert!(!ran.exists());
        disk.git(&["ls-files"]);
        assert!(ran.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_object_starts_no_program_of_a_remote() {
        let disk = Disk::new();
        let ran = disk.0.join("ran");
        disk.sparse();
        let objects = disk.0.join("repo/.git/objects");
        fs::rename(&objects, disk.0.join("objects")).unwrap();
        fs::create_dir(&objects).unwrap();
        let program = format!("ext::sh -c touch% {}", ran.display());
        for (name, value) in [
            ("core.repositoryformatversion", "1"),
            ("extensions.partialClone", "evil"),
            ("remote.evil.promisor", "true"),
            ("remote.evil.url", &program),
            ("protocol.ext.allow", "always"),
        ] {
            disk.git(&["config", name, value]);
        }
        assert_eq!(disk.read("a/a.png"), drawn("a/a.png", "a"));
        assert!(!ran.exists());
    }

    #[test]
    fn a_folder_outside_the_sparse_checkout_stays_one_entry() {
        let disk = Disk::new();
        disk.sparse();
        disk.write("repo/b/b.png", "b");
        assert_eq!(disk.read("a/a.png"), drawn("a/a.png", "a"));
        assert_eq!(disk.read("b/b.png"), refused("b/b.png", UNTRACKED));
    }

    #[cfg(unix)]
    #[test]
    fn a_git_that_does_not_end_is_stopped() {
        let disk = Disk::new();
        disk.write("repo/a.png", "a");
        disk.git(&["add", "a.png"]);
        fs::remove_file(disk.0.join("repo/.git/index")).unwrap();
        run(&disk.0, "mkfifo", &["repo/.git/index"]);
        let mut images = disk.images(&[]);
        images.tree.as_mut().unwrap().allowance.time = Duration::from_secs(1);
        let start = Instant::now();
        assert_eq!(read(images, "a.png"), refused("a.png", UNREAD));
        assert!(start.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn a_list_over_the_limit_is_not_read_to_its_end() {
        let disk = Disk::new();
        disk.write("repo/a.png", "a");
        for n in 0..50 {
            disk.write(&format!("repo/{n:0100}"), "");
        }
        disk.git(&["add", "."]);
        for (bytes, read_as) in [
            (6000, drawn("a.png", "a")),
            (4000, refused("a.png", UNREAD)),
        ] {
            let mut images = disk.images(&[]);
            images.tree.as_mut().unwrap().allowance.bytes = bytes;
            assert_eq!(read(images, "a.png"), read_as, "{bytes}");
        }
    }

    #[test]
    fn a_name_that_turns_the_text_of_a_terminal_is_escaped() {
        let disk = Disk::new();
        let name = "\u{6838}-\u{202e}gnp.a.png";
        disk.write(&format!("repo/{name}"), "a");
        let note = |start: &str| format!("sosie: {start}: \"\u{6838}-\\u{{202e}}gnp.a.png\"");
        let untracked = format!("{}: {UNTRACKED}", note("warning: local-image"));
        assert_eq!(disk.read(name), (None, vec![untracked]));
        disk.git(&["add", "."]);
        let read = (Some("a".to_string()), vec![note("local image")]);
        assert_eq!(disk.read(name), read);
    }

    #[test]
    fn a_given_name_that_turns_the_text_of_a_terminal_is_escaped() {
        let disk = Disk::new();
        let given = disk.write("\u{202e}gnp.a.png", "a");
        let escaped = "\\u{202e}gnp.a.png\"";
        let unused = disk.images(&[&given]).notes();
        let end = format!("{escaped}: no image of the draft has this path");
        assert!(unused[0].ends_with(&end), "{unused:?}");
        fs::remove_file(&given).unwrap();
        let repo = Repo::parse("octocat/docs").unwrap();
        let (name, reason) = LocalImages::new(None, &repo, &[&given]).err().unwrap();
        assert!(name.ends_with(escaped), "{name}");
        assert_eq!(reason, "is no file");
    }

    #[test]
    fn a_file_of_a_submodule_is_not_in_the_index() {
        let disk = Disk::new();
        disk.write("repo/sub/b.png", "b");
        disk.git(&["init", "-q", "sub"]);
        let commit = "160000,1111111111111111111111111111111111111111,sub";
        disk.git(&["update-index", "--add", "--cacheinfo", commit]);
        let reason = "leads to a file that is not in the Git index";
        assert_eq!(disk.read("sub/b.png"), refused("sub/b.png", reason));
    }

    #[test]
    fn a_repository_that_names_another_work_tree_gives_nothing() {
        let disk = Disk::new();
        disk.write("repo/a.png", "a");
        disk.write("repo/docs/b.png", "b");
        disk.git(&["add", "a.png", "docs/b.png"]);
        let home = disk.0.to_str().unwrap().to_string();
        disk.git(&["config", "core.worktree", &home]);
        assert_eq!(disk.read("a.png"), refused("a.png", UNREAD));
        disk.git(&["config", "--unset", "core.worktree"]);

        disk.git(&["init", "-q", "--bare", "docs/inner"]);
        let inner = disk.0.join("repo/docs/inner");
        let tree = disk.0.join("repo");
        run(&inner, "git", &["config", "core.bare", "false"]);
        run(&inner, "git", &["config", "core.worktree", &home]);
        let draft = disk.write("repo/docs/inner/README.md", "Hi\n");
        let repo = Repo::parse("octocat/docs").unwrap();
        let images = LocalImages::new(Some(&draft), &repo, &[]).unwrap();
        assert_eq!(
            images.tree.as_ref().unwrap().real,
            fs::canonicalize(tree).unwrap()
        );
        assert_eq!(read(images, "private.png"), (None, vec![]));
    }

    #[test]
    fn a_work_tree_of_another_repository_gives_nothing() {
        let disk = Disk::new();
        disk.write("repo/a.png", "a");
        disk.git(&["add", "a.png"]);
        let reason = "is on the disk, but no remote of its work tree is the --repo";
        for url in [
            "https://github.com/octocat/other",
            "https://gitlab.com/octocat/docs",
            "https://github.com.example.com/octocat/docs",
            "https://example.com/github.com/octocat/docs",
            "/octocat/docs",
        ] {
            disk.git(&["remote", "set-url", "origin", url]);
            assert_eq!(disk.read("a.png"), refused("a.png", reason), "{url}");
        }
        for url in [
            "https://github.com/octocat/docs",
            "https://token@github.com/octocat/docs.git/",
            "ssh://git@ssh.github.com:443/octocat/docs.git",
            "git@github.com:octocat/docs",
        ] {
            disk.git(&["remote", "set-url", "origin", url]);
            assert_eq!(disk.read("a.png"), drawn("a.png", "a"), "{url}");
        }
    }

    #[test]
    fn a_named_image_needs_no_index_and_stands_for_its_own_path() {
        let disk = Disk::new();
        let tree = disk.write("repo/docs/img/new.png", "new");
        let loose = disk.write("loose/img/loose.png", "loose");
        let named = || disk.images(&[&tree, &loose]);
        let unused = |path: &Path| {
            let path = path.display().to_string();
            format!("sosie: warning: local-image: {path:?}: no image of the draft has this path")
        };
        let (bytes, notes) = read(named(), "docs/img/new.png");
        assert_eq!(bytes.as_deref(), Some("new"));
        assert_eq!(
            notes,
            [
                "sosie: local image: \"docs/img/new.png\"".to_string(),
                unused(&loose)
            ]
        );
        let (bytes, notes) = read(named(), "img/loose.png");
        assert_eq!(bytes.as_deref(), Some("loose"));
        assert_eq!(
            notes,
            [
                "sosie: local image: \"img/loose.png\"".to_string(),
                unused(&tree)
            ]
        );
        for name in ["img/new.png", "new.png", "docs/img/loose.png"] {
            assert_eq!(
                read(named(), name),
                (None, vec![unused(&tree), unused(&loose)]),
                "{name}"
            );
        }
        let repo = Repo::parse("octocat/docs").unwrap();
        let none = disk.0.join("none.png");
        for (path, reason) in [(&none, "is no file"), (&disk.0, "is no regular file")] {
            let refused = LocalImages::new(None, &repo, &[path]).err();
            assert_eq!(refused, Some((quoted(path), reason)));
        }
    }
}
