//! The error type of the fallible engine APIs.
use std::fmt;

/// An engine error.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A pattern failed to compile. `name` is its rule (or the pattern itself when it has none).
    Pattern {
        /// The rule, e.g. `views.run`.
        name: String,
        /// What the regex engine reported.
        message: String,
    },
    /// A chat request that is not an array of message objects.
    Request {
        /// What is wrong with it.
        message: String,
    },
    /// The scan of the input stopped early (a backtracking rule reached its step limit) and the redactor's
    /// [`LimitPolicy`](crate::LimitPolicy) is `Refuse`.
    Incomplete,
    /// A date that is not a calendar date from 0001-01-01 to 9999-12-31.
    InvalidDate {
        /// The date as given.
        value: String,
    },
    /// No date for "today": the target has no system clock (`wasm32-unknown-unknown`) and the redactor was built
    /// without [`today`](crate::RedactorBuilder::today) or [`today_from`](crate::RedactorBuilder::today_from).
    NoClock,
    /// The input is longer than the redactor's [`max_input_bytes`](crate::RedactorBuilder::max_input_bytes).
    InputTooLarge {
        /// The size of the input in UTF-8 bytes (for a chat request: of its texts, or of the JSON request).
        len: usize,
        /// The limit it exceeds.
        limit: usize,
    },
    /// Full mode without a usable judge model, found when the redactor is built: its directory or one
    /// of its files is missing, the published model is not in the cache and downloading is off
    /// (`OPENANONYMIZER_OFFLINE`), or this build has no model support (the `model` feature; never in WebAssembly).
    JudgeModel {
        /// What is missing.
        message: String,
    },
    /// The judge failed on a text: its model could not be loaded, or it could not score the text's candidates.
    Judge {
        /// What failed.
        message: String,
    },
    /// The published judge model could not be downloaded into the cache, or a downloaded file did not match its
    /// published SHA-256 and size (it was deleted). See [`download_model`](crate::download_model).
    ModelDownload {
        /// What failed.
        message: String,
    },
    /// A mode name other than `fast` and `full`, the former names `precise` (now `fast`), `strict` and `balanced`
    /// (now `full`) included.
    InvalidMode {
        /// The name as given.
        value: String,
    },
    /// A surrogate profile name other than `invalid` and `valid`, the former names `strict` (now `invalid`) and
    /// `utility` (now `valid`) included.
    InvalidSurrogateProfile {
        /// The name as given.
        value: String,
    },
    /// Options that do not go together, such as keyed placeholders without a key.
    InvalidOption {
        /// What is wrong.
        message: String,
    },
    /// Surrogates without a key need a random key, and the target has no random source
    /// (`wasm32-unknown-unknown` without [`random_from`](crate::RedactorBuilder::random_from), or a source that
    /// failed). The call fails rather than draw surrogates from a fixed seed.
    NoRandom,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Pattern { name, message } => write!(f, "pattern {name}: {message}"),
            Error::Request { message } => write!(f, "chat request: {message}"),
            Error::Incomplete => {
                f.write_str("incomplete scan: a rule reached its step limit, the text may hold undetected values")
            }
            Error::InvalidDate { value } => {
                write!(f, "invalid date {value:?}: expected a calendar date from 0001-01-01 to 9999-12-31")
            }
            Error::NoClock => f.write_str("no clock on this target: set a fixed today() or a today_from() source"),
            Error::InputTooLarge { len, limit } => write!(f, "input too large: {len} bytes, the limit is {limit}"),
            Error::JudgeModel { message } => write!(f, "no judge model: {message}"),
            Error::Judge { message } => write!(f, "judge: {message}"),
            Error::ModelDownload { message } => f.write_str(message),
            Error::InvalidMode { value } => match crate::judge::renamed_mode(value) {
                Some(now) => write!(
                    f,
                    "invalid mode {value:?}: mode '{value}' was renamed to '{now}' \
                     (the modes are \"fast\" and \"full\")"
                ),
                None => write!(f, "invalid mode {value:?}: expected \"fast\" or \"full\""),
            },
            Error::InvalidSurrogateProfile { value } => match crate::surrogate::renamed_profile(value) {
                Some(now) => write!(
                    f,
                    "invalid surrogate profile {value:?}: surrogate profile '{value}' was renamed to '{now}' \
                     (the profiles are \"invalid\" and \"valid\")"
                ),
                None => write!(f, "invalid surrogate profile {value:?}: expected \"invalid\" or \"valid\""),
            },
            Error::InvalidOption { message } => write!(f, "invalid options: {message}"),
            Error::NoRandom => f.write_str(
                "no random source: surrogates without a placeholder key need one (crypto.getRandomValues in WebAssembly)",
            ),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_the_pattern() {
        let e = crate::matching::Rx::try_from_spec(&crate::matching::RuleSpec::regex("("))
            .expect_err("an unbalanced group fails");
        assert!(matches!(&e, Error::Pattern { name, .. } if name == "("));
        assert!(e.to_string().starts_with("pattern (: "), "{e}");
        let _: &dyn std::error::Error = &e;
    }
}
