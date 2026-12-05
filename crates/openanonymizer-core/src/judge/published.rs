//! Where Full mode find the judge model: the directory given to the builder, else the one in
//! [`JUDGE_DIR_ENV`](super::JUDGE_DIR_ENV), else the published model in the local cache, downloaded into it first when it is not there.
//!
//! The published model is `openanonymizer/openanonymizer-model` on Hugging Face, pinned by the SHA-256 and size of
//! each file (`openanonymizer_model::published`). The cache root is `OPENANONYMIZER_CACHE_DIR`, else
//! `openanonymizer` in the platform's cache directory; the model is in `<root>/judge/<revision>/`.
//! `OPENANONYMIZER_OFFLINE=1` (or `HF_HUB_OFFLINE=1`) turns downloading off. Without the `model` feature there is
//! no model support at all, and these functions return [`Error::JudgeModel`].
use crate::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The model directory of a judge mode: `explicit`, else `env` (the value of [`JUDGE_DIR_ENV`](super::JUDGE_DIR_ENV)) when it is not
/// empty, else what `published` gives (the cache, or a download).
pub(crate) fn model_dir(
    explicit: Option<PathBuf>,
    env: Option<OsString>,
    published: impl FnOnce() -> Result<PathBuf, Error>,
) -> Result<PathBuf, Error> {
    if let Some(dir) = explicit {
        return Ok(dir);
    }
    if let Some(dir) = env.filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    published()
}

/// The published model's directory under the environment's cache root, downloaded first if needed.
pub(crate) fn published_model() -> Result<PathBuf, Error> {
    imp::published_model()
}

/// Download the published model into the cache, unless the cache already holds it (verified), and return its
/// directory. `cache_dir` replaces the cache root (`OPENANONYMIZER_CACHE_DIR`, else `openanonymizer` in the
/// platform's cache directory); the model goes to `<root>/judge/<revision>/`. Honours `OPENANONYMIZER_OFFLINE` and
/// `HF_HUB_OFFLINE` like the redactor: offline, only the cache is used.
///
/// # Errors
/// [`Error::ModelDownload`] when a download fails or a file does not match its published SHA-256 and size (the
/// file is deleted); [`Error::JudgeModel`] offline without the model in the cache, or without the `model` feature.
pub fn download_model(cache_dir: Option<&Path>) -> Result<PathBuf, Error> {
    imp::download_model(cache_dir)
}

/// The directory the published model is cached in (`<root>/judge/<revision>/`), whether or not it is there.
///
/// # Errors
/// [`Error::ModelDownload`] when there is no cache root (no `OPENANONYMIZER_CACHE_DIR` and no home directory);
/// [`Error::JudgeModel`] without the `model` feature.
pub fn model_cache_dir(cache_dir: Option<&Path>) -> Result<PathBuf, Error> {
    imp::model_cache_dir(cache_dir)
}

/// The cached model's directory when the cache holds every file of the published model, verified; None
/// otherwise. Nothing is downloaded.
///
/// # Errors
/// As [`model_cache_dir`], and [`Error::ModelDownload`] when a cached file cannot be read.
pub fn cached_model(cache_dir: Option<&Path>) -> Result<Option<PathBuf>, Error> {
    imp::cached_model(cache_dir)
}

#[cfg(feature = "model")]
mod imp {
    use crate::error::Error;
    use openanonymizer_model::published::JUDGE;
    use openanonymizer_model::{ModelError, Source};
    use std::path::{Path, PathBuf};

    /// The engine error of a model error: a failed download or check is [`Error::ModelDownload`], anything else
    /// (an offline cache miss) [`Error::JudgeModel`].
    pub(super) fn engine_error(e: &ModelError) -> Error {
        match e {
            ModelError::Download { .. } | ModelError::Checksum { .. } => {
                Error::ModelDownload { message: e.to_string() }
            }
            _ => Error::JudgeModel { message: e.to_string() },
        }
    }

    fn root(cache_dir: Option<&Path>) -> Result<PathBuf, Error> {
        match cache_dir {
            Some(dir) => Ok(dir.to_path_buf()),
            None => openanonymizer_model::cache_root().map_err(|e| engine_error(&e)),
        }
    }

    pub(super) fn published_model() -> Result<PathBuf, Error> {
        openanonymizer_model::judge_dir().map_err(|e| engine_error(&e))
    }

    pub(super) fn download_model(cache_dir: Option<&Path>) -> Result<PathBuf, Error> {
        openanonymizer_model::fetch(&JUDGE, &root(cache_dir)?, &Source::from_env()).map_err(|e| engine_error(&e))
    }

    pub(super) fn model_cache_dir(cache_dir: Option<&Path>) -> Result<PathBuf, Error> {
        Ok(JUDGE.dir_in(&root(cache_dir)?))
    }

    pub(super) fn cached_model(cache_dir: Option<&Path>) -> Result<Option<PathBuf>, Error> {
        openanonymizer_model::cached(&JUDGE, &root(cache_dir)?).map_err(|e| engine_error(&e))
    }
}

#[cfg(not(feature = "model"))]
mod imp {
    use crate::error::Error;
    use std::path::{Path, PathBuf};

    fn unsupported() -> Error {
        Error::JudgeModel {
            message: "this build has no model support (the `model` feature), so it cannot use or download the \
                      judge model"
                .to_owned(),
        }
    }

    pub(super) fn published_model() -> Result<PathBuf, Error> {
        Err(unsupported())
    }

    pub(super) fn download_model(_cache_dir: Option<&Path>) -> Result<PathBuf, Error> {
        Err(unsupported())
    }

    pub(super) fn model_cache_dir(_cache_dir: Option<&Path>) -> Result<PathBuf, Error> {
        Err(unsupported())
    }

    pub(super) fn cached_model(_cache_dir: Option<&Path>) -> Result<Option<PathBuf>, Error> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::unnecessary_wraps, reason = "stands in for published_model")]
    fn published() -> Result<PathBuf, Error> {
        Ok(PathBuf::from("/cache/openanonymizer/judge/main"))
    }

    fn never() -> Result<PathBuf, Error> {
        panic!("the cache is not consulted when a directory is given")
    }

    #[test]
    fn the_given_directory_comes_first_then_the_variable_then_the_cache() {
        let given = Some(PathBuf::from("/given"));
        let env = || Some(OsString::from("/env"));
        assert_eq!(model_dir(given.clone(), env(), never).unwrap(), Path::new("/given"));
        assert_eq!(model_dir(given, None, never).unwrap(), Path::new("/given"));
        assert_eq!(model_dir(None, env(), never).unwrap(), Path::new("/env"));
        assert_eq!(model_dir(None, None, published).unwrap(), Path::new("/cache/openanonymizer/judge/main"));
        assert_eq!(
            model_dir(None, Some(OsString::new()), published).unwrap(),
            Path::new("/cache/openanonymizer/judge/main"),
            "an empty variable is unset"
        );
        let failed = || Err(Error::ModelDownload { message: "synthetic".into() });
        assert_eq!(model_dir(None, None, failed), Err(Error::ModelDownload { message: "synthetic".into() }));
    }

    #[cfg(feature = "model")]
    #[test]
    fn download_and_checksum_failures_are_model_download_errors() {
        use openanonymizer_model::ModelError;
        let download = ModelError::Download { message: "x".into() };
        let checksum = ModelError::Checksum { file: "f".into(), message: "x".into() };
        let offline = ModelError::Offline { dir: PathBuf::from("/c") };
        assert!(matches!(imp::engine_error(&download), Error::ModelDownload { .. }));
        assert!(matches!(imp::engine_error(&checksum), Error::ModelDownload { .. }));
        assert!(matches!(imp::engine_error(&offline), Error::JudgeModel { .. }));
        let dir = model_cache_dir(Some(Path::new("/c"))).unwrap();
        assert_eq!(dir, Path::new("/c/judge").join(openanonymizer_model::published::REVISION));
    }

    #[cfg(not(feature = "model"))]
    #[test]
    fn without_the_model_feature_nothing_is_downloaded() {
        assert!(matches!(download_model(None), Err(Error::JudgeModel { .. })));
        assert!(matches!(published_model(), Err(Error::JudgeModel { .. })));
    }
}
