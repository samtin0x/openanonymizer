//! The published model in a local cache: found there when every file is present and verified, else
//! downloaded from Hugging Face (or a mirror), verified and stored.
//!
//! The cache root is [`CACHE_DIR_ENV`] (`OPENANONYMIZER_CACHE_DIR`) when it is set, else `openanonymizer` in the
//! platform's cache directory (`$XDG_CACHE_HOME` or `~/.cache` on Linux and other Unix systems,
//! `~/Library/Caches` on macOS, `%LOCALAPPDATA%` on Windows). A release lives in `<root>/judge/<revision>/`.
//!
//! A file is verified when its size and SHA-256 are those of the release's file table ([`crate::published`]). A
//! download streams into a temporary file of the same directory (`.<name>.<pid>-<n>.part`), which is checked and
//! then renamed into place, so a file under its final name was always verified first; a file that fails the check
//! is deleted. A lock file (`.lock`) serialises downloaders of one directory, across threads and processes: the
//! first downloads, the others wait and then find the files in place. A process remembers the files it verified
//! (path, size, modification time), so it reads each one once.
//!
//! [`OFFLINE_ENV`] (`OPENANONYMIZER_OFFLINE`) or [`HF_OFFLINE_ENV`] (`HF_HUB_OFFLINE`) set to `1` (or `true`,
//! `yes`, `on`) turns downloading off: only the cache is used. [`BASE_URL_ENV`] (`OPENANONYMIZER_MODEL_BASE_URL`)
//! replaces `https://huggingface.co`, for a mirror or a test server; the files are checked the same way. The proxy
//! of `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY` (and `NO_PROXY`) is used. The model is public: no token is needed,
//! and [`TOKEN_ENV`] (`HF_TOKEN`), when set, is sent to `https://huggingface.co` alone, never to a mirror or to the
//! host Hugging Face redirects to.
use crate::published::JUDGE;
use crate::ModelError;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// The environment variable that names the cache root.
pub const CACHE_DIR_ENV: &str = "OPENANONYMIZER_CACHE_DIR";
/// The environment variable that turns downloading off.
pub const OFFLINE_ENV: &str = "OPENANONYMIZER_OFFLINE";
/// Hugging Face's variable that turns downloading off, honoured as well.
pub const HF_OFFLINE_ENV: &str = "HF_HUB_OFFLINE";
/// The environment variable that replaces [`DEFAULT_BASE_URL`]: a mirror, or a test server.
pub const BASE_URL_ENV: &str = "OPENANONYMIZER_MODEL_BASE_URL";
/// The environment variable of an optional Hugging Face token, sent to [`DEFAULT_BASE_URL`] only.
pub const TOKEN_ENV: &str = "HF_TOKEN";
/// Where the files are downloaded from: `{base}/{repo}/resolve/{revision}/{file}`.
pub const DEFAULT_BASE_URL: &str = "https://huggingface.co";

/// The lock file of a release directory.
const LOCK_FILE: &str = ".lock";
/// The suffix of a download in progress.
const PART_SUFFIX: &str = ".part";
/// The read and write buffer of a download or a check.
const BUFFER: usize = 1 << 20;

/// One file of a model release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFile {
    /// The file name, in the repository and in the cache.
    pub name: &'static str,
    /// The SHA-256 of the file, in lower-case hex.
    pub sha256: &'static str,
    /// The size of the file in bytes.
    pub size: u64,
}

/// A model release: a repository, a revision and the files it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Release {
    /// The Hugging Face repository, `owner/name`.
    pub repo: &'static str,
    /// The revision: a branch name or a commit hash.
    pub revision: &'static str,
    /// The files, each with its SHA-256 and size.
    pub files: &'static [ModelFile],
}

impl Release {
    /// The directory of the release under the cache root `root`: `<root>/judge/<revision>`.
    #[must_use]
    pub fn dir_in(&self, root: &Path) -> PathBuf {
        root.join("judge").join(self.revision)
    }

    /// The download URL of `file` under `base_url`: `{base}/{repo}/resolve/{revision}/{file}`.
    #[must_use]
    pub fn url(&self, base_url: &str, file: &ModelFile) -> String {
        format!("{}/{}/resolve/{}/{}", base_url.trim_end_matches('/'), self.repo, self.revision, file.name)
    }
}

/// Where and whether to download.
#[derive(Clone, PartialEq, Eq)]
pub struct Source {
    base_url: String,
    token: Option<String>,
    offline: bool,
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Source")
            .field("base_url", &without_userinfo(&self.base_url))
            .field("token", &self.token.as_ref().map(|_| ".."))
            .field("offline", &self.offline)
            .finish()
    }
}

impl Source {
    /// Downloads from `base_url`, with no token.
    #[must_use]
    pub fn new(base_url: impl Into<String>) -> Source {
        Source { base_url: base_url.into(), token: None, offline: false }
    }

    /// The source the environment describes: [`BASE_URL_ENV`] (default [`DEFAULT_BASE_URL`]), [`TOKEN_ENV`],
    /// [`OFFLINE_ENV`] and [`HF_OFFLINE_ENV`].
    #[must_use]
    pub fn from_env() -> Source {
        Source::from_vars(|k| std::env::var_os(k))
    }

    fn from_vars(var: impl Fn(&str) -> Option<OsString>) -> Source {
        let text = |k: &str| var(k).and_then(|v| v.into_string().ok()).filter(|v| !v.trim().is_empty());
        Source {
            base_url: text(BASE_URL_ENV).unwrap_or_else(|| DEFAULT_BASE_URL.to_owned()),
            token: text(TOKEN_ENV).map(|t| t.trim().to_owned()),
            offline: [OFFLINE_ENV, HF_OFFLINE_ENV].iter().any(|k| text(k).is_some_and(|v| truthy(&v))),
        }
    }

    /// With downloading turned off (`true`) or on.
    #[must_use]
    pub fn offline(mut self, on: bool) -> Source {
        self.offline = on;
        self
    }

    /// With a Hugging Face token, sent to [`DEFAULT_BASE_URL`] only.
    #[must_use]
    pub fn token(mut self, token: Option<String>) -> Source {
        self.token = token;
        self
    }

    /// The base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Whether downloading is off.
    #[must_use]
    pub fn is_offline(&self) -> bool {
        self.offline
    }

    /// The token to send: only to Hugging Face itself.
    fn token_to_send(&self) -> Option<&str> {
        (self.base_url.trim_end_matches('/') == DEFAULT_BASE_URL).then_some(self.token.as_deref()).flatten()
    }
}

/// `1`, `true`, `yes` or `on`, in any case.
fn truthy(v: &str) -> bool {
    ["1", "true", "yes", "on"].iter().any(|t| v.trim().eq_ignore_ascii_case(t))
}

/// The cache root: [`CACHE_DIR_ENV`] when set, else `openanonymizer` in the platform's cache directory.
///
/// # Errors
/// [`ModelError::Download`] when neither gives a directory (no home directory).
pub fn cache_root() -> Result<PathBuf, ModelError> {
    cache_root_from(std::env::consts::OS, |k| std::env::var_os(k), std::env::home_dir)
}

fn cache_root_from(
    os: &str,
    var: impl Fn(&str) -> Option<OsString>,
    home: impl FnOnce() -> Option<PathBuf>,
) -> Result<PathBuf, ModelError> {
    if let Some(dir) = var(CACHE_DIR_ENV).filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    platform_cache_dir(os, &var, home).map(|d| d.join("openanonymizer")).ok_or_else(|| ModelError::Download {
        message: format!("no cache directory for the judge model: set {CACHE_DIR_ENV}"),
    })
}

/// The platform's cache directory on `os` (a [`std::env::consts::OS`] value).
fn platform_cache_dir(
    os: &str,
    var: &impl Fn(&str) -> Option<OsString>,
    home: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    let absolute = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute());
    match os {
        "windows" => absolute("LOCALAPPDATA"),
        "macos" => absolute("HOME").or_else(home).map(|h| h.join("Library").join("Caches")),
        _ => absolute("XDG_CACHE_HOME").or_else(|| absolute("HOME").or_else(home).map(|h| h.join(".cache"))),
    }
}

/// The directory of the published judge model ([`JUDGE`]) under the cache root of the environment, downloaded
/// first unless the cache holds it (see [`fetch`]).
///
/// # Errors
/// As [`fetch`], and [`cache_root`].
pub fn judge_dir() -> Result<PathBuf, ModelError> {
    fetch(&JUDGE, &cache_root()?, &Source::from_env())
}

/// The directory of `release` under the cache root `root`, when it holds every file of the release, verified.
///
/// # Errors
/// [`ModelError::Download`] when a file of the cache cannot be read.
pub fn cached(release: &Release, root: &Path) -> Result<Option<PathBuf>, ModelError> {
    let dir = release.dir_in(root);
    for file in release.files {
        if !verified(&dir.join(file.name), file)? {
            return Ok(None);
        }
    }
    Ok(Some(dir))
}

/// The directory of `release` under the cache root `root`: from the cache when every file is there and verified,
/// else after downloading the missing (or damaged) files from `source`. Safe to call from several threads and
/// processes at once: one downloads, the others wait for it.
///
/// # Errors
/// [`ModelError::Offline`] when the cache lacks a file and `source` is offline; [`ModelError::Download`] when a
/// download or a cache write fails; [`ModelError::Checksum`] when a downloaded file has another size or SHA-256 than
/// the release says (it is deleted).
pub fn fetch(release: &Release, root: &Path, source: &Source) -> Result<PathBuf, ModelError> {
    if let Some(dir) = cached(release, root)? {
        return Ok(dir);
    }
    let dir = release.dir_in(root);
    if source.offline {
        return Err(ModelError::Offline { dir });
    }
    fs::create_dir_all(&dir).map_err(|e| io_error(&dir, &e))?;
    let lock_path = dir.join(LOCK_FILE);
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|e| io_error(&lock_path, &e))?;
    lock.lock().map_err(|e| io_error(&lock_path, &e))?;
    // every downloader holds the lock while it writes, so a partial file now is one a stopped process left behind
    remove_partial_files(&dir);
    let agent = agent(source);
    for file in release.files {
        if !verified(&dir.join(file.name), file)? {
            download(&agent, source, &release.url(&source.base_url, file), &dir, file)?;
        }
    }
    drop(lock);
    Ok(dir)
}

/// The HTTP client: rustls with the Mozilla roots, the environment's proxy, HTTPS only for an HTTPS base URL
/// (redirects included), bounded connection and response waits (the body has none: the model is 340 MB).
fn agent(source: &Source) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(source.base_url.starts_with("https://"))
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .user_agent(format!("openanonymizer/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Download `file` from `url` into `dir`: into a temporary file, checked, then renamed into place. The temporary
/// file is deleted on any failure.
fn download(agent: &ureq::Agent, source: &Source, url: &str, dir: &Path, file: &ModelFile) -> Result<(), ModelError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let part = dir.join(format!(".{}.{}-{n}{PART_SUFFIX}", file.name, std::process::id()));
    let result = download_to(agent, source, url, &part, file).and_then(|()| {
        let path = dir.join(file.name);
        fs::rename(&part, &path).map_err(|e| io_error(&path, &e))?;
        remember(&path)
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn download_to(
    agent: &ureq::Agent,
    source: &Source,
    url: &str,
    part: &Path,
    file: &ModelFile,
) -> Result<(), ModelError> {
    let shown = without_userinfo(url);
    let failed = |e: &dyn fmt::Display| ModelError::Download { message: format!("{shown}: {e}") };
    let mut request = agent.get(url);
    if let Some(token) = source.token_to_send() {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let response = request.call().map_err(|e| failed(&e))?;
    let mut body = response.into_body().into_reader().take(file.size.saturating_add(1));
    let mut out = File::create_new(part).map_err(|e| io_error(part, &e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; BUFFER];
    let mut len = 0u64;
    loop {
        let n = match body.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(failed(&e)),
        };
        hasher.update(&buffer[..n]);
        out.write_all(&buffer[..n]).map_err(|e| io_error(part, &e))?;
        len += n as u64;
    }
    out.sync_all().map_err(|e| io_error(part, &e))?;
    drop(out);
    let mismatch = |message: String| ModelError::Checksum { file: file.name.to_owned(), message };
    if len > file.size {
        return Err(mismatch(format!("more than the {} bytes expected from {shown}", file.size)));
    }
    if len < file.size {
        return Err(mismatch(format!("{len} bytes from {shown}, {} expected", file.size)));
    }
    let digest = hex(&hasher.finalize());
    if !digest.eq_ignore_ascii_case(file.sha256) {
        return Err(mismatch(format!("SHA-256 {digest} from {shown}, {} expected", file.sha256)));
    }
    Ok(())
}

/// What a process remembers of a file it verified: its path, size and modification time.
type Stamp = (PathBuf, u64, Option<SystemTime>);

/// The files this process verified, unchanged since.
static VERIFIED: Mutex<Vec<Stamp>> = Mutex::new(Vec::new());

fn stamp(path: &Path, meta: &fs::Metadata) -> Stamp {
    (path.to_path_buf(), meta.len(), meta.modified().ok())
}

/// Remember the file at `path` as verified.
fn remember(path: &Path) -> Result<(), ModelError> {
    let meta = fs::metadata(path).map_err(|e| io_error(path, &e))?;
    let stamp = stamp(path, &meta);
    let mut known = VERIFIED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    known.retain(|(p, ..)| p != path);
    known.push(stamp);
    Ok(())
}

/// Whether the file at `path` has the size and SHA-256 of `file`. A file this process verified before, with the
/// same size and modification time, is not read again.
fn verified(path: &Path, file: &ModelFile) -> Result<bool, ModelError> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_error(path, &e)),
    };
    if !meta.is_file() || meta.len() != file.size {
        return Ok(false);
    }
    let stamp = stamp(path, &meta);
    if VERIFIED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(&stamp) {
        return Ok(true);
    }
    if !sha256_of(path)?.eq_ignore_ascii_case(file.sha256) {
        return Ok(false);
    }
    remember(path)?;
    Ok(true)
}

/// The SHA-256 of the file at `path`, in lower-case hex.
fn sha256_of(path: &Path) -> Result<String, ModelError> {
    let mut f = File::open(path).map_err(|e| io_error(path, &e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; BUFFER];
    loop {
        match f.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(io_error(path, &e)),
        }
    }
    Ok(hex(&hasher.finalize()))
}

/// Delete the partial downloads in `dir` (best effort).
fn remove_partial_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') && name.ends_with(PART_SUFFIX) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// `url` without a `user:password@` part, for messages.
fn without_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    match rest[..authority_end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_owned(),
    }
}

fn io_error(path: &Path, e: &io::Error) -> ModelError {
    ModelError::Download { message: format!("{}: {e}", path.display()) }
}

#[cfg(test)]
mod tests;
