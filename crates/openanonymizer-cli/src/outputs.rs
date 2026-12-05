//! The files a redaction can write besides its output: the values-free release, the mapping (which holds the
//! original values, so it is written only to a file of its own, readable by its owner alone) and the run manifest.
use crate::options::{take_flag, take_value};
use openanonymizer_core::{Manifest, Mapping, Redaction, Redactor, Replace};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The paths of `--release-out`, `--mapping-out` and `--manifest-out`, and `--with-originals`.
#[derive(Debug, Default)]
pub(crate) struct Outputs {
    pub(crate) release: Option<PathBuf>,
    pub(crate) mapping: Option<PathBuf>,
    pub(crate) manifest: Option<PathBuf>,
    /// The caller accepts original values on stdout in surrogate mode.
    pub(crate) with_originals: bool,
}

impl Outputs {
    /// The output options of `args`, and the other arguments. The mapping file must be a file of its own.
    pub(crate) fn from(args: &[String]) -> Result<(Outputs, Vec<String>), String> {
        let (release, args) = take_value(args, "--release-out")?;
        let (mapping, args) = take_value(&args, "--mapping-out")?;
        let (manifest, args) = take_value(&args, "--manifest-out")?;
        let (with_originals, args) = take_flag(&args, "--with-originals");
        let outputs = Outputs {
            release: release.map(PathBuf::from),
            mapping: mapping.map(PathBuf::from),
            manifest: manifest.map(PathBuf::from),
            with_originals,
        };
        if let Some(m) = &outputs.mapping {
            if [&outputs.release, &outputs.manifest].into_iter().flatten().any(|other| same_file(m, other)) {
                return Err("--mapping-out must name a file of its own, apart from the release and manifest".into());
            }
        }
        Ok((outputs, args))
    }

    /// Whether the redaction must keep its mapping: for a release or a mapping file.
    pub(crate) fn split(&self) -> bool {
        self.release.is_some() || self.mapping.is_some()
    }

    /// Refuse to print original values next to surrogates, unless `--with-originals` says the caller wants them:
    /// `what` names the output that would hold them.
    pub(crate) fn check_originals(&self, r: &Redactor, what: &str) -> Result<(), String> {
        if r.replace() == Replace::Surrogate && !self.with_originals {
            return Err(format!(
                "{what} holds the original values next to their surrogates: add --with-originals to print them, \
                 or use --release-out and --mapping-out"
            ));
        }
        Ok(())
    }

    /// Write the mapping JSON, then the release (one JSON result per line), each to its file when asked for.
    pub(crate) fn write_release<S: AsRef<str>>(&self, releases: &[S], mapping: &Mapping) -> Result<(), String> {
        if let Some(path) = &self.mapping {
            write(path, &mapping.to_json(), true)?;
        }
        if let Some(path) = &self.release {
            self.apart_from_mapping(path)?;
            let lines: Vec<&str> = releases.iter().map(AsRef::as_ref).collect();
            write(path, &lines.join("\n"), false)?;
        }
        Ok(())
    }

    /// Refuse to write `path` over the mapping file, once that exists: a second guard for two spellings of one new
    /// file that [`Outputs::from`] could not tell apart (a case-insensitive file system).
    fn apart_from_mapping(&self, path: &Path) -> Result<(), String> {
        match &self.mapping {
            Some(m) if same_file(path, m) => {
                Err(format!("{}: the mapping file; --mapping-out must name a file of its own", path.display()))
            }
            _ => Ok(()),
        }
    }

    /// Write the manifest of one redaction by `r`, when asked for.
    pub(crate) fn write_manifest_of(&self, r: &Redactor, redaction: &Redaction) -> Result<(), String> {
        let Some(path) = &self.manifest else { return Ok(()) };
        self.apart_from_mapping(path)?;
        let mut manifest = Manifest::new(r);
        manifest.add(redaction);
        write(path, &manifest.to_json(), false)
    }

    /// Write the manifest of `results` (JSON results of `r`), when asked for.
    pub(crate) fn write_manifest<S: AsRef<str>>(&self, r: &Redactor, results: &[S]) -> Result<(), String> {
        let Some(path) = &self.manifest else { return Ok(()) };
        self.apart_from_mapping(path)?;
        let mut manifest = Manifest::new(r);
        for result in results {
            manifest.add_json(result.as_ref()).map_err(|e| e.to_string())?;
        }
        write(path, &manifest.to_json(), false)
    }
}

/// Whether `a` and `b` name the same file: the same path, the same path once resolved (a file that does not exist
/// yet by its directory, so `./x.json` and `x.json` are one file), or the same file on disk.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((resolved(a), resolved(b)), (Some(x), Some(y)) if x == y) || same_inode(a, b)
}

/// The absolute path of `path` with its links resolved: the file's own when it exists, else its directory's and
/// its file name.
fn resolved(path: &Path) -> Option<PathBuf> {
    if let Ok(p) = path.canonicalize() {
        return Some(p);
    }
    let name = path.file_name()?;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    Some(dir.canonicalize().ok()?.join(name))
}

/// Whether `a` and `b` both exist and are one file (a hard link, or another spelling on a case-insensitive file
/// system).
#[cfg(unix)]
fn same_inode(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(x), Ok(y)) if (x.dev(), x.ino()) == (y.dev(), y.ino()))
}

#[cfg(not(unix))]
fn same_inode(_: &Path, _: &Path) -> bool {
    false
}

/// Write `content` and a newline to `path`. A private file (owner read and write only, on Unix) when `private`:
/// written to a new file of that mode beside `path`, then renamed over it, so an existing file's mode or a symbolic
/// link at `path` never applies to it.
fn write(path: &Path, content: &str, private: bool) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if !private {
        let mut file = std::fs::File::create(path).map_err(err)?;
        return writeln!(file, "{content}").map_err(err);
    }
    let name = path.file_name().ok_or_else(|| format!("{}: not a file name", path.display()))?;
    let tmp = path.with_file_name(format!(".{}.{}.tmp", name.to_string_lossy(), std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&tmp).and_then(|mut file| {
        writeln!(file, "{content}")?;
        file.sync_all()
    });
    match written.and_then(|()| std::fs::rename(&tmp, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(err(e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn output_paths_are_taken_from_the_arguments() {
        let (o, rest) = Outputs::from(&args(&["--release-out", "r.json", "--mapping-out=m.json", "f.txt"])).unwrap();
        assert_eq!(o.release, Some(PathBuf::from("r.json")));
        assert_eq!(o.mapping, Some(PathBuf::from("m.json")));
        assert_eq!((o.split(), o.manifest, o.with_originals, rest), (true, None, false, args(&["f.txt"])));
        assert!(!Outputs::from(&args(&["--manifest-out", "x"])).unwrap().0.split());
        assert!(Outputs::from(&args(&["--with-originals"])).unwrap().0.with_originals);
        assert!(Outputs::from(&args(&["--release-out", "x", "--mapping-out", "x"])).is_err());
        assert!(Outputs::from(&args(&["--manifest-out", "x", "--mapping-out", "x"])).is_err());
    }

    #[test]
    fn one_new_file_written_two_ways_is_one_file() {
        let dir = std::env::temp_dir().join(format!("openanonymizer-cli-spellings-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let (plain, dotted, back) =
            (dir.join("new.json"), dir.join(".").join("new.json"), dir.join("sub").join("..").join("new.json"));
        assert!(!plain.exists());
        for other in [&dotted, &back] {
            let release = Outputs::from(&args(&["--release-out", &s(other), "--mapping-out", &s(&plain)]));
            assert!(release.is_err(), "{}", other.display());
            let manifest = Outputs::from(&args(&["--manifest-out", &s(&plain), "--mapping-out", &s(other)]));
            assert!(manifest.is_err(), "{}", other.display());
        }
        assert!(Outputs::from(&args(&["--release-out", "./new.json", "--mapping-out", "new.json"])).is_err());
        assert!(Outputs::from(&args(&["--release-out", &s(&dir.join("r.json")), "--mapping-out", &s(&plain)])).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_release_and_manifest_never_overwrite_the_mapping() {
        let dir = std::env::temp_dir().join(format!("openanonymizer-cli-overwrite-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mapping, link) = (dir.join("m.json"), dir.join("other.json"));
        // a link to the mapping file, which does not exist yet: two names the arguments cannot tell apart
        std::os::unix::fs::symlink(&mapping, &link).unwrap();
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let (o, _) = Outputs::from(&args(&["--release-out", &s(&link), "--mapping-out", &s(&mapping)])).unwrap();
        assert!(o.write_release(&["{}"], &Mapping::new()).is_err(), "the release names the mapping's file");
        assert_eq!(std::fs::read_to_string(&mapping).unwrap(), "{\"entries\":[]}\n");
        let o = Outputs { mapping: Some(mapping.clone()), manifest: Some(link), ..Outputs::default() };
        assert!(o.write_manifest(&Redactor::new(), &[] as &[&str]).is_err());
        assert_eq!(std::fs::read_to_string(&mapping).unwrap(), "{\"entries\":[]}\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn surrogates_print_originals_only_when_asked() {
        let surrogates = Redactor::builder().replace(Replace::Surrogate).build();
        let quiet = Outputs::default();
        assert!(quiet.check_originals(&surrogates, "--json").is_err());
        assert!(quiet.check_originals(&Redactor::new(), "--json").is_ok());
        let asked = Outputs { with_originals: true, ..Outputs::default() };
        assert!(asked.check_originals(&surrogates, "--json").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn the_mapping_file_is_private_even_when_it_exists() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("openanonymizer-cli-mapping-{}", std::process::id()));
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let o = Outputs { mapping: Some(path.clone()), ..Outputs::default() };
        o.write_release(&["{}"], &Mapping::new()).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"entries\":[]}\n");
        std::fs::remove_file(&path).unwrap();
    }
}
