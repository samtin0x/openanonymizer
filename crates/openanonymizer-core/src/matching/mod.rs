//! Regex matching on code-point offsets: the compiled patterns ([`Rx`], including ordered choices between rules),
//! word lists ([`Lexicon`]) and word lists split into two rules ([`Split`]), their per-thread search state and the
//! literal prefixes every match starts with.
mod cache;
mod charset;
pub mod hash;
mod lexicon;
pub mod rx;
mod scratch;
#[cfg(feature = "parallel")]
pub(crate) use scratch::transient;
pub mod spec;
mod split;
pub mod stats;

pub(crate) use charset::{is_regex_digit, CharSet};
pub use lexicon::{Lexicon, LexiconWords};
pub use rx::{match_prefixes, Rx, RxMatch, PREFIX_LEN};
pub use spec::RuleSpec;
pub use split::Split;
