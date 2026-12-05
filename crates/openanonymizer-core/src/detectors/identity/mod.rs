//! National and other personal identifiers: checksum-typed values, the national registry layouts, cue-bound
//! values, labelled values, document numbers named by their noun and partly disclosed values.

use crate::matching::Rx;
use crate::text::chars::is_digit;
use crate::{rule, rules};
use std::collections::HashSet;
use std::sync::LazyLock;

macro_rules! set {
    ($n:expr) => {
        LazyLock::new(|| rules::set($n))
    };
}

pub(crate) mod acronym;
pub(crate) mod binding;
pub mod contextual;
pub mod id_labels;
pub mod labelled;
pub(crate) mod local;
pub mod partial;
pub(crate) mod quantity;
pub mod registry;
pub(crate) mod runs;
pub(crate) mod schemes;
pub mod typed;

pub use contextual::contextual;
pub use registry::registry_ids;
pub use runs::runs;
pub use typed::typed;

pub const CUE_WINDOW: usize = 80;
pub const NEG_WINDOW: usize = 40;
pub const AFTER_WINDOW: usize = 25;
pub const HINT_WINDOW: usize = 40;
pub const UNVERIFIED: &str = "ID_UNVERIFIED";
/// The typed checksum finders run only on texts with at least this many digits.
pub const MIN_DIGITS_FOR_TYPED: usize = 4;

pub(crate) type LazySet = LazyLock<HashSet<String>>;
pub(crate) type LazyRx = LazyLock<Rx>;

pub(crate) static SEP: LazyRx = rule!("identity.sep");
pub(crate) static CLAUSE_OPEN: LazyRx = rule!("identity.clause_open");
pub(crate) static TOKEN: LazyRx = rule!("identity.token");
pub(crate) static SENTENCE_END: LazyRx = rule!("identity.sentence_end");
pub(crate) static LABEL_AFTER: LazyRx = rule!("identity.label_after");
pub(crate) static DATE: LazyRx = rule!("identity.date");
pub(crate) static UUID: LazyRx = rule!("identity.uuid");
pub(crate) static TIGHT: LazyRx = rule!("identity.tight");
pub(crate) static DOC_TOKEN: LazyRx = rule!("identity.doc_token");
pub(crate) static NOT_ID_CUE: LazySet = set!("identity.not_id_cue");
pub(crate) static DOC_KINDS: LazySet = set!("identity.doc_kinds");
pub(crate) static ALNUM_DOCS: LazySet = set!("identity.alnum_docs");

/// `s` without the separators of a written number (spaces, tabs, dots, hyphens and en dashes).
pub(crate) fn strip_separators(s: &str) -> String {
    SEP.replace_all(s, "")
}
pub(crate) fn digits_only(s: &str) -> String {
    s.chars().filter(|&c| is_digit(c)).collect()
}

#[cfg(test)]
mod tests {
    use crate::cues::Cues;
    use crate::detectors::{Match, Reason};
    use crate::text::Text;
    use openanonymizer_stdnum::Date;

    const TODAY: Date = (2026, 1, 15);

    pub(super) fn run(f: fn(&Text, &Cues) -> Vec<Match>, s: &str) -> Vec<(usize, usize, String, String, Reason)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, TODAY, false);
        f(&t, &cues).into_iter().map(|m| (m.start, m.end, m.kind, m.value, m.reason)).collect()
    }
}
