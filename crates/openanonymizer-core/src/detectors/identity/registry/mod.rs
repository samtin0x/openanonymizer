//! National identifier layouts found without a cue, with evidence tiers.

use crate::matching::Rx;
use crate::{rule, rules};
use std::collections::HashSet;
use std::sync::LazyLock;

mod bare;
mod dates;
mod layouts;
mod scan;

pub use bare::{bare, bare_match, bare_validate, BareSpec};
pub use dates::{days_from_civil, epoch_ms, Clock, Stamp};
pub use layouts::{spec_shape, spec_validate, IdSpec, SPECS};
pub use scan::registry_ids;

/// Evidence tier of an identifier layout, ordered weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Weak,
    Medium,
    Strong,
}

pub static BARE: LazyLock<Rx> = rule!("registry.rx_bare");
pub static TYPES: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("registry.types"));

pub fn compact(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}
