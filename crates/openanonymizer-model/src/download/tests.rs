//! The download logic against a local HTTP server that serves small fake files.
use super::*;
use crate::published::{FILES, REPO, REVISION};
use crate::{MODEL_FILE, TOKENIZER_FILE};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::{Arc, Barrier};

/// A request the server saw: its path, and whether it carried an `Authorization` header.
type Hit = (String, bool);

/// An HTTP/1.1 server on 127.0.0.1 that serves `files` by path (404 otherwise), each after `delay`.
struct Server {
    base_url: String,
    hits: Arc<Mutex<Vec<Hit>>>,
}

impl Server {
    fn start(files: HashMap<String, Vec<u8>>, delay: Duration) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(Mutex::new(vec![]));
        let (files, seen) = (Arc::new(files), Arc::clone(&hits));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (files, seen) = (Arc::clone(&files), Arc::clone(&seen));
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let mut auth = false;
                    loop {
                        let mut header = String::new();
                        if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                            break;
                        }
                        auth |= header.to_ascii_lowercase().starts_with("authorization:");
                    }
                    seen.lock().unwrap().push((path.clone(), auth));
                    std::thread::sleep(delay);
                    let mut stream = stream;
                    let _ = match files.get(&path) {
                        Some(body) => {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body))
                        }
                        None => stream
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                    };
                });
            }
        });
        Server { base_url, hits }
    }

    fn hits(&self) -> Vec<Hit> {
        self.hits.lock().unwrap().clone()
    }
}

/// A test release of `files` (name, content), with their true SHA-256 and size.
fn release(revision: &'static str, files: &[(&'static str, &[u8])]) -> Release {
    let table: Vec<ModelFile> = files
        .iter()
        .map(|(name, content)| ModelFile {
            name,
            sha256: Box::leak(hex(&Sha256::digest(content)).into_boxed_str()),
            size: content.len() as u64,
        })
        .collect();
    Release { repo: "test/judge", revision, files: Box::leak(table.into_boxed_slice()) }
}

/// The server's files for `release`: `content` by URL path.
fn served(release: &Release, files: &[(&str, &[u8])]) -> HashMap<String, Vec<u8>> {
    files
        .iter()
        .map(|(name, content)| (format!("/{}/resolve/{}/{name}", release.repo, release.revision), content.to_vec()))
        .collect()
}

const MODEL: &[u8] = b"not really an onnx model";
const TOKENIZER: &[u8] = b"{\"not\": \"really a tokenizer\"}";

/// A fresh, empty cache root for one test.
fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openanonymizer-download-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_download_is_verified_stored_and_then_reused() {
    let files: [(&str, &[u8]); 2] = [("model_int8.onnx", MODEL), ("tokenizer.json", TOKENIZER)];
    let release = release("r1", &files);
    let server = Server::start(served(&release, &files), Duration::ZERO);
    let root = root("reuse");
    let source = Source::new(&server.base_url);
    assert_eq!(cached(&release, &root).unwrap(), None);
    let dir = fetch(&release, &root, &source).unwrap();
    assert_eq!(dir, root.join("judge").join("r1"));
    assert_eq!(fs::read(dir.join("model_int8.onnx")).unwrap(), MODEL);
    assert_eq!(fs::read(dir.join("tokenizer.json")).unwrap(), TOKENIZER);
    assert_eq!(entries(&dir), [".lock", "model_int8.onnx", "tokenizer.json"], "no partial file is left");
    assert_eq!(server.hits().len(), 2);
    assert_eq!(fetch(&release, &root, &source).unwrap(), dir, "the cache is used");
    assert_eq!(cached(&release, &root).unwrap(), Some(dir.clone()));
    assert_eq!(server.hits().len(), 2, "nothing is downloaded again");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_damaged_cached_file_is_downloaded_again() {
    let files: [(&str, &[u8]); 2] = [("model_int8.onnx", MODEL), ("tokenizer.json", TOKENIZER)];
    let release = release("r2", &files);
    let server = Server::start(served(&release, &files), Duration::ZERO);
    let root = root("damaged");
    let source = Source::new(&server.base_url);
    let dir = fetch(&release, &root, &source).unwrap();
    // the same size, another content and modification time: the remembered check no longer applies
    let damaged = dir.join("model_int8.onnx");
    fs::write(&damaged, vec![b'x'; MODEL.len()]).unwrap();
    File::options()
        .write(true)
        .open(&damaged)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_hours(24))
        .unwrap();
    assert_eq!(cached(&release, &root).unwrap(), None, "a file with another SHA-256 is not the model");
    assert_eq!(fetch(&release, &root, &source).unwrap(), dir);
    assert_eq!(fs::read(&damaged).unwrap(), MODEL);
    assert_eq!(server.hits().len(), 3, "only the damaged file is downloaded again");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_file_with_another_sha256_is_deleted_and_reported() {
    let files: [(&str, &[u8]); 1] = [("model_int8.onnx", MODEL)];
    let release = release("r3", &files);
    let mut tampered = MODEL.to_vec();
    tampered[0] ^= 1;
    let served: [(&str, &[u8]); 1] = [("model_int8.onnx", &tampered)];
    let server = Server::start(self::served(&release, &served), Duration::ZERO);
    let root = root("checksum");
    let err = fetch(&release, &root, &Source::new(&server.base_url)).unwrap_err();
    let ModelError::Checksum { file, message } = &err else { panic!("{err:?}") };
    assert_eq!(file, "model_int8.onnx");
    assert!(message.contains("SHA-256") && message.contains(release.files[0].sha256), "{message}");
    assert!(err.to_string().contains("was deleted"), "{err}");
    assert_eq!(entries(&release.dir_in(&root)), [".lock"], "neither the file nor a partial file is kept");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_file_of_another_size_is_deleted_and_reported() {
    let files: [(&str, &[u8]); 1] = [("tokenizer.json", TOKENIZER)];
    let release = release("r4", &files);
    let longer = [TOKENIZER, b"more"].concat();
    let shorter = &TOKENIZER[..4];
    for (body, says) in [(&longer[..], "more than"), (shorter, "4 bytes")] {
        let served: [(&str, &[u8]); 1] = [("tokenizer.json", body)];
        let server = Server::start(self::served(&release, &served), Duration::ZERO);
        let root = root(&format!("size-{}", body.len()));
        let err = fetch(&release, &root, &Source::new(&server.base_url)).unwrap_err();
        assert!(matches!(&err, ModelError::Checksum { message, .. } if message.contains(says)), "{err:?}");
        assert_eq!(entries(&release.dir_in(&root)), [".lock"]);
        fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn a_failed_request_is_a_download_error() {
    let files: [(&str, &[u8]); 1] = [("model_int8.onnx", MODEL)];
    let release = release("r5", &files);
    let server = Server::start(HashMap::new(), Duration::ZERO);
    let root = root("404");
    let err = fetch(&release, &root, &Source::new(&server.base_url)).unwrap_err();
    let ModelError::Download { message } = &err else { panic!("{err:?}") };
    assert!(message.contains("/test/judge/resolve/r5/model_int8.onnx") && message.contains("404"), "{message}");
    assert_eq!(entries(&release.dir_in(&root)), [".lock"]);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn offline_uses_the_cache_alone() {
    let files: [(&str, &[u8]); 2] = [("model_int8.onnx", MODEL), ("tokenizer.json", TOKENIZER)];
    let release = release("r6", &files);
    let server = Server::start(served(&release, &files), Duration::ZERO);
    let root = root("offline");
    let offline = Source::new(&server.base_url).offline(true);
    let err = fetch(&release, &root, &offline).unwrap_err();
    assert_eq!(err, ModelError::Offline { dir: release.dir_in(&root) });
    let message = err.to_string();
    assert!(message.contains("OPENANONYMIZER_OFFLINE") && message.contains("judge_model"), "{message}");
    assert!(message.contains("openanonymizer model download"), "{message}");
    assert!(server.hits().is_empty(), "nothing is requested offline");
    assert!(!root.exists(), "nothing is written offline");
    let dir = fetch(&release, &root, &Source::new(&server.base_url)).unwrap();
    assert_eq!(fetch(&release, &root, &offline).unwrap(), dir, "a cached model is used offline");
    assert_eq!(server.hits().len(), 2);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn concurrent_first_use_downloads_each_file_once() {
    let files: [(&str, &[u8]); 2] = [("model_int8.onnx", MODEL), ("tokenizer.json", TOKENIZER)];
    let release = release("r7", &files);
    // a slow server, so that every thread asks before the first download is done
    let server = Server::start(served(&release, &files), Duration::from_millis(150));
    let root = root("concurrent");
    let threads = 8;
    let barrier = Arc::new(Barrier::new(threads));
    let handles: Vec<_> = (0..threads)
        .map(|_| {
            let (barrier, root, source) = (Arc::clone(&barrier), root.clone(), Source::new(&server.base_url));
            std::thread::spawn(move || {
                barrier.wait();
                fetch(&release, &root, &source)
            })
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap().unwrap(), release.dir_in(&root));
    }
    let mut paths: Vec<String> = server.hits().into_iter().map(|(p, _)| p).collect();
    paths.sort();
    assert_eq!(paths, ["/test/judge/resolve/r7/model_int8.onnx", "/test/judge/resolve/r7/tokenizer.json"]);
    assert_eq!(fs::read(release.dir_in(&root).join("model_int8.onnx")).unwrap(), MODEL);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_partial_file_left_behind_is_removed() {
    let files: [(&str, &[u8]); 1] = [("tokenizer.json", TOKENIZER)];
    let release = release("r8", &files);
    let server = Server::start(served(&release, &files), Duration::ZERO);
    let root = root("partial");
    let dir = release.dir_in(&root);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".tokenizer.json.999-0.part"), b"half").unwrap();
    fetch(&release, &root, &Source::new(&server.base_url)).unwrap();
    assert_eq!(entries(&dir), [".lock", "tokenizer.json"]);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_token_goes_to_hugging_face_only() {
    let token = Some("hf_synthetic".to_owned());
    assert_eq!(Source::new(DEFAULT_BASE_URL).token(token.clone()).token_to_send(), Some("hf_synthetic"));
    assert_eq!(Source::new("https://huggingface.co/").token(token.clone()).token_to_send(), Some("hf_synthetic"));
    assert_eq!(Source::new("https://mirror.example").token(token.clone()).token_to_send(), None);
    assert_eq!(Source::new("https://huggingface.co.example").token(token.clone()).token_to_send(), None);
    let files: [(&str, &[u8]); 1] = [("tokenizer.json", TOKENIZER)];
    let release = release("r9", &files);
    let server = Server::start(served(&release, &files), Duration::ZERO);
    let root = root("token");
    fetch(&release, &root, &Source::new(&server.base_url).token(token)).unwrap();
    assert_eq!(server.hits(), [("/test/judge/resolve/r9/tokenizer.json".to_owned(), false)], "no token to a mirror");
    let debug = format!("{:?}", Source::new("https://user:secret@mirror.example").token(Some("hf_x".into())));
    assert!(!debug.contains("secret") && !debug.contains("hf_x"), "{debug}");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_environment_sets_the_source() {
    let vars = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    };
    let s = Source::from_vars(vars(&[]));
    assert_eq!((s.base_url(), s.is_offline(), s.token.as_deref()), (DEFAULT_BASE_URL, false, None));
    let s = Source::from_vars(vars(&[(BASE_URL_ENV, "http://127.0.0.1:9"), (TOKEN_ENV, " hf_t ")]));
    assert_eq!((s.base_url(), s.token.as_deref()), ("http://127.0.0.1:9", Some("hf_t")));
    for on in ["1", "true", "YES", "on"] {
        assert!(Source::from_vars(|k| (k == OFFLINE_ENV).then(|| on.into())).is_offline(), "{on}");
        assert!(Source::from_vars(|k| (k == HF_OFFLINE_ENV).then(|| on.into())).is_offline(), "{on}");
    }
    for off in ["0", "false", "", "no"] {
        assert!(!Source::from_vars(|k| (k == OFFLINE_ENV).then(|| off.into())).is_offline(), "{off}");
    }
}

#[test]
fn the_cache_root_is_the_variable_then_the_platform_s() {
    let none = || None;
    let home = || Some(PathBuf::from("/home/fallback"));
    let vars = |pairs: Vec<(&'static str, &'static str)>| {
        move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    };
    let linux = |pairs| cache_root_from("linux", vars(pairs), none);
    assert_eq!(linux(vec![(CACHE_DIR_ENV, "/data/oa"), ("HOME", "/home/u")]).unwrap(), Path::new("/data/oa"));
    assert_eq!(linux(vec![("XDG_CACHE_HOME", "/xdg"), ("HOME", "/home/u")]).unwrap(), Path::new("/xdg/openanonymizer"));
    assert_eq!(
        linux(vec![("XDG_CACHE_HOME", "relative"), ("HOME", "/home/u")]).unwrap(),
        Path::new("/home/u/.cache/openanonymizer"),
        "a relative XDG_CACHE_HOME is ignored"
    );
    assert_eq!(
        cache_root_from("linux", vars(vec![]), home).unwrap(),
        Path::new("/home/fallback/.cache/openanonymizer")
    );
    assert!(matches!(linux(vec![]), Err(ModelError::Download { message }) if message.contains(CACHE_DIR_ENV)));
    assert_eq!(
        cache_root_from("macos", vars(vec![("HOME", "/Users/u"), ("XDG_CACHE_HOME", "/xdg")]), none).unwrap(),
        Path::new("/Users/u/Library/Caches/openanonymizer")
    );
    if cfg!(windows) {
        let windows = cache_root_from("windows", vars(vec![("LOCALAPPDATA", r"C:\Users\u\AppData\Local")]), none);
        assert_eq!(windows.unwrap(), Path::new(r"C:\Users\u\AppData\Local\openanonymizer"));
    }
    assert!(cache_root_from("windows", vars(vec![("HOME", "/home/u")]), home).is_err(), "LOCALAPPDATA alone");
}

#[test]
fn urls_and_directories_follow_the_release() {
    let file = ModelFile { name: "tokenizer.json", sha256: "", size: 0 };
    let r = Release { repo: "o/n", revision: "abc123", files: &[] };
    assert_eq!(r.url("https://huggingface.co/", &file), "https://huggingface.co/o/n/resolve/abc123/tokenizer.json");
    assert_eq!(r.dir_in(Path::new("/c")), Path::new("/c/judge/abc123"));
    assert_eq!(without_userinfo("https://u:p@host.example/x@y"), "https://host.example/x@y");
    assert_eq!(without_userinfo("http://127.0.0.1:8/a"), "http://127.0.0.1:8/a");
}

#[test]
fn the_published_table_names_the_model_files() {
    assert_eq!(JUDGE.repo, REPO);
    assert_eq!(JUDGE.revision, REVISION);
    assert!(!REVISION.is_empty() && !REVISION.contains(['/', '\\', '.']), "a safe directory name");
    for f in FILES {
        assert_eq!(f.sha256.len(), 64, "{}", f.name);
        assert!(f.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)), "{}", f.name);
        assert!(f.size > 0);
    }
    for name in [MODEL_FILE, TOKENIZER_FILE] {
        assert!(FILES.iter().any(|f| f.name == name), "{name}");
    }
}
