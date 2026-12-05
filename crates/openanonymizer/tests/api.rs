//! The public surface of the facade crate: what a Rust user can name and rely on.
use openanonymizer::{observe, Date, Error, Mapping, Reason, Redaction, Redactor, VERSION};

#[test]
fn version_is_the_crate_version() {
    assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
}

#[test]
fn redactor_round_trip() {
    let r = Redactor::builder().today(Date::new(2026, 1, 15).unwrap()).build();
    let Redaction { text, matches, .. } = r.redact("Mi DNI es 48213067F").unwrap();
    assert_eq!(text, "Mi DNI es <ES_DNI_1>");
    assert_eq!((matches[0].start, matches[0].end, matches[0].reason), (10, 19, Reason::Checksum));
    let mut m = Mapping::new();
    r.redact_with("DNI 48213067F", &mut m).unwrap();
    assert_eq!(m.value_of("<ES_DNI_1>"), Some("48213067F"));
}

#[test]
fn error_is_a_std_error() {
    fn is_error<E: std::error::Error + Send + Sync + 'static>() {}
    is_error::<Error>();
}

#[test]
fn compile_stats_are_recorded() {
    Redactor::new().analyze("mail ana.example@example.org").unwrap();
    let stats = observe::compile_stats();
    assert!(!stats.is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn today_utc_is_a_plausible_date() {
    let today = openanonymizer::today_utc();
    assert!(today >= Date::new(2026, 1, 1).unwrap(), "{today}");
}

#[test]
fn dates_are_checked() {
    assert!(Date::new(2026, 2, 29).is_err());
    assert_eq!("2028-02-29".parse::<Date>().map(|d| (d.year(), d.month(), d.day())), Ok((2028, 2, 29)));
    assert!(matches!(Date::try_from((2026, 13, 1)), Err(Error::InvalidDate { .. })));
}
