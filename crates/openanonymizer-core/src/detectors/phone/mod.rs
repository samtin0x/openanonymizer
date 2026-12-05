//! Phone numbers.
//!
//! International numbers ('+' or '00', a calling code) that their plan accepts are found with the typed
//! identifiers (`intl_phones`). [`NationalPhones`] runs after the cue-bound values: national-format numbers
//! checked against the numbering plans, then the international numbers a phone word names outside their plan
//! (`PHONE_UNVERIFIED` when not even their length is possible). Both use the numbering plans of [`plan`].

mod context;
mod intl;
mod national;
pub mod plan;
mod regions;
mod shape;

pub(crate) use intl::intl_phones;
pub use national::{national_phones, NationalPhones};
pub(crate) use regions::REGIONS;

use crate::detectors::identity::LazyRx;
use crate::rule;
use crate::text::Text;

static EXT: LazyRx = rule!("phone.ext");
static AMOUNT: LazyRx = rule!("phone.amount");
static COMPOUND: LazyRx = rule!("phone.compound");
static CURRENCY: LazyRx = rule!("phone.currency");
static TIME_AFTER: LazyRx = rule!("phone.time_after");
static UNIT_AFTER: LazyRx = rule!("registry.unit_after");

/// The end of a phone span ending at `b`, extended over a trailing extension ("ext. 3421", ", poste 4421", " x204",
/// "分機2281").
fn ext_end(text: &Text, b: usize) -> usize {
    EXT.find_anchored(text, b, text.len()).map_or(b, |m| m.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        let t = Text::new("0612345678 ext. 3421, 0612345678, poste 44, 0612345678 x204 0612345678 分機2281");
        assert_eq!(ext_end(&t, 10), 20);
        assert_eq!(ext_end(&t, 32), 42);
        assert_eq!(ext_end(&t, 54), 59);
        assert_eq!(ext_end(&t, 70), 77);
        assert_eq!(ext_end(&t, 20), 20);
    }
}
