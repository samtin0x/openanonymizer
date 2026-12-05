//! Pins the engine's documented behaviour at its limits (docs/security.md), so a change to it is a visible,
//! deliberate test update: the backtracking engine's step limit, the cost of pathological inputs and the input size
//! limit. What a call does when a rule reaches its step limit (the scan is incomplete and the result follows the
//! redactor's `LimitPolicy`) is tested in the engine's unit tests, which can make any run stop.
use openanonymizer_core::matching::{RuleSpec, Rx};
use openanonymizer_core::text::Text;
use openanonymizer_core::{Error, Redactor, DEFAULT_MAX_INPUT_BYTES};
use std::sync::mpsc;
use std::time::Duration;

/// Run `f` on its own thread and fail if it takes longer than `secs` (a pathological input would otherwise hang
/// the test run instead of failing it).
fn within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(secs)).unwrap_or_else(|_| panic!("did not finish within {secs} s"))
}

/// docs/security.md: a rule called directly, outside an analysis, treats a run that reaches the step limit as "no
/// match" for that start and goes on at the next one. (Inside an analysis the run marks the call incomplete instead,
/// and the call skips every later backtracking run.)
///
/// `(?=a)(?:a*)*c|a` needs the backtracking engine (a lookahead) and backtracks exponentially on a run of `a`
/// without a `c`. Without a step limit the leftmost match in `"x" + "a" * 22` is `(1, 2)`; here the attempt at
/// start 1 exceeds the 10M-step limit, and the search reports the next start that fits in the limit.
#[test]
fn documented_backtrack_limit_outside_an_analysis() {
    let rx = Rx::from_spec(&RuleSpec {
        backtrack: Some(r"(?=a)(?:a*)*c|a".into()),
        prefilter: Some(r"(?:a*)*c|a".into()),
        ..RuleSpec::default()
    });
    assert_eq!(rx.engine(), "backtrack");
    let span = |n: usize| {
        let t = Text::new(&format!("x{}", "a".repeat(n)));
        rx.find(&t, 0, t.len()).map(|m| (m.start, m.end))
    };
    // below the limit: the leftmost match
    assert_eq!(span(16), Some((1, 2)));
    // above it: start 1 is skipped and a later "a" is returned instead
    let got = span(22).expect("a later start still matches");
    assert!(got.0 > 1, "start 1 no longer exceeds the backtrack limit: {got:?} (update docs/security.md)");
    assert_eq!(got.1, got.0 + 1);
}

/// docs/security.md: 1 MiB of repeated spelled-out digits ("one one one ...") runs on the regex engine
/// (`views.run`), in time linear in the input (about 1 s in a release build).
#[test]
fn documented_spoken_digit_run_is_not_pathological() {
    for unit in ["one ", "four one one one ", "zero-nine "] {
        let text = unit.repeat((1 << 20) / unit.len());
        let found = within(120, move || Redactor::new().analyze(&text).unwrap());
        assert!(found.complete, "{unit:?}");
    }
}

/// docs/security.md: text dense with identifiers costs time linear in its length: the finders check candidates
/// against earlier findings through sorted indexes, and every value is still found. Linearity is checked as a growth
/// rate (4x the text may take at most about 4x the time; a quadratic finder would take 16x), not as a wall-clock
/// limit, so the test holds on slow machines and debug builds.
#[test]
fn documented_identifier_dense_text_is_linear() {
    let dni = "DNI 48213067F, ";
    let mixed = "IBAN ES91 2100 0418 4502 0005 1332, tarjeta 4111 1111 1111 1111 exp 09/29, BSN 123456782, \
                 call +34 612 345 678, IMEI 493861257042134, user: marta_k92, card ending in 4417, \
                 passport no. KR4417302, 41.40338, 2.17403 is where I am\n";
    for unit in [dni, mixed] {
        let small = growth_time(unit, 32 << 10);
        let large = growth_time(unit, 128 << 10);
        assert!(
            large < small * 9 + Duration::from_millis(500),
            "4x the text took {large:?} against {small:?}: no longer linear (update docs/security.md)"
        );
    }
    let text = dni.repeat((64 << 10) / dni.len());
    let n = text.matches("DNI").count();
    let found = within(600, move || Redactor::new().analyze(&text).unwrap());
    assert!(found.complete);
    assert_eq!(found.matches.len(), n);
    assert!(found.matches.iter().all(|m| m.kind == "ES_DNI"));
}

/// docs/security.md: text dense with names costs time linear in its length too: a given name repeated in a person
/// context, names with their e-mail addresses (whose parts are looked for again), and many distinct names after a
/// title (each looked for again in the whole text).
#[test]
fn documented_name_dense_text_is_linear() {
    let distinct = |bytes: usize| {
        let syl = ["ka", "lo", "mi", "ne", "ru", "sa", "to", "vi", "be", "do"];
        let mut s = String::new();
        let mut k = 0usize;
        while s.len() < bytes {
            let name: String = (0..4).map(|d| syl[(k / 10usize.pow(d)) % 10]).collect();
            s.push_str("Dr. ");
            s.push_str(&name[..1].to_uppercase());
            s.push_str(&name[1..]);
            s.push_str(" called. ");
            k += 1;
        }
        s
    };
    for make in [
        &(|b: usize| "thanks Anna. ".repeat(b / 13)) as &dyn Fn(usize) -> String,
        &|b: usize| "Sarah Jones <sarah.jones@example.com>, ".repeat(b / 39),
        &distinct,
    ] {
        let (small, large) = (make(32 << 10), make(128 << 10));
        let (small, large) = (text_time(small), text_time(large));
        assert!(
            large < small * 9 + Duration::from_millis(500),
            "4x the text took {large:?} against {small:?}: no longer linear (update docs/security.md)"
        );
    }
}

/// The best of two timed analyses of `unit` repeated to about `bytes`, after one untimed warm-up call.
fn growth_time(unit: &'static str, bytes: usize) -> Duration {
    text_time(unit.repeat(bytes / unit.len()))
}

/// The best of two timed analyses of `text`, after one untimed warm-up call.
fn text_time(text: String) -> Duration {
    let unit: String = text.chars().take(64).collect();
    within(600, move || {
        let r = Redactor::new();
        r.analyze(&unit).unwrap();
        (0..2)
            .map(|_| {
                let t0 = std::time::Instant::now();
                assert!(r.analyze(&text).unwrap().complete);
                t0.elapsed()
            })
            .min()
            .unwrap()
    })
}

/// docs/security.md: an input longer than `max_input_bytes` (10 MiB by default) fails with `InputTooLarge` before
/// any work is done. Up to the limit the whole input is analysed, and offsets far into a large non-ASCII input are
/// exact code points. (Internally a code-point index is a `u32`, so inputs of 4 Gi code points or more are out of
/// range; the default limit keeps every input far below that.)
#[test]
fn documented_input_size_limit() {
    let unit = "gr\u{f6}\u{df}e caf\u{e9} \u{1f600} \u{65e5}\u{672c} ";
    let mut s = unit.repeat((1 << 20) / unit.len() + 1);
    let prefix_chars = s.chars().count();
    s.push_str("mail ana.example@example.org");
    assert!(s.len() > 1 << 20);
    let len = s.len();
    let tight = Redactor::builder().max_input_bytes(len).build();
    assert_eq!(
        tight.to_builder().max_input_bytes(len - 1).build().analyze(&s),
        Err(Error::InputTooLarge { len, limit: len - 1 })
    );
    let ms = within(120, move || tight.analyze(&s).unwrap().matches);
    let m = ms.last().expect("the e-mail at the end is found");
    assert_eq!((m.kind.as_str(), m.start, m.end), ("EMAIL", prefix_chars + 5, prefix_chars + 28));

    let over = "a".repeat(DEFAULT_MAX_INPUT_BYTES + 1);
    let err = within(5, move || Redactor::new().redact_text_json(&over));
    assert_eq!(err, Err(Error::InputTooLarge { len: DEFAULT_MAX_INPUT_BYTES + 1, limit: DEFAULT_MAX_INPUT_BYTES }));
}
