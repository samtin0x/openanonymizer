//! Tests of the street anchors: street types before and after the name, glued types, USPS suffixes and the
//! house numbers that complete them.

use super::*;

fn streets(s: &str) -> Vec<(String, Need)> {
    let t = Text::new(s);
    let f = Text::from(fold(s));
    street_anchors(&t, &f).into_iter().map(|sp| (t.sub(sp.start, sp.end).to_owned(), sp.need)).collect()
}

#[test]
fn a_prefix_type_with_a_house_number() {
    assert_eq!(streets("Vivo en Calle Mayor 12, Madrid."), [("Calle Mayor 12, Madrid".into(), Need::Nothing)]);
    assert_eq!(streets("Envoyez au 9 rue des Lilas"), [("9 rue des Lilas".into(), Need::Nothing)]);
    assert!(streets("Calle Mayor sin n\u{fa}mero").is_empty(), "no number");
}

#[test]
fn a_bare_prefix_needs_a_second_signal() {
    assert_eq!(streets("Plaza 4 de la liga"), [("Plaza 4 de la liga".into(), Need::Signal)]);
    assert!(streets("Camino 8 km").is_empty(), "a count after the number");
}

#[test]
fn a_suffix_type_after_a_capitalised_name() {
    assert_eq!(streets("K\u{f6}lcsey utca 63"), [("K\u{f6}lcsey utca 63".into(), Need::Nothing)]);
    assert_eq!(streets("Olavs gate 6"), [("Olavs gate 6".into(), Need::Nothing)]);
    assert_eq!(streets("Hotel gate 9"), [("Hotel gate 9".into(), Need::Signal)], "a gate that is not a street");
    assert!(streets("i Terminal gate 9").is_empty(), "the name says airport");
    assert!(streets("Boarding ved V\u{e6}rnes gate 35").is_empty(), "an airport gate");
}

#[test]
fn glued_types_and_abbreviations() {
    assert_eq!(streets("Ahornstra\u{df}e 9"), [("Ahornstra\u{df}e 9".into(), Need::Nothing)]);
    assert_eq!(streets("Sitzplatz 23"), [("Sitzplatz 23".into(), Need::Signal)]);
    assert_eq!(streets("Hauptstr. 5"), [("Hauptstr. 5".into(), Need::Nothing)]);
    assert_eq!(streets("Storgt. 5"), [("Storgt. 5".into(), Need::Signal)]);
    assert_eq!(streets("Ringstr.12"), [("Ringstr.12".into(), Need::Nothing)]);
    assert_eq!(streets("Kungsg. 44."), [("Kungsg. 44".into(), Need::SignalBesidesResidence)]);
    assert!(streets("Hamburg. 5 Leute").is_empty(), "a sentence end");
}

#[test]
fn a_year_only_makes_the_run_weak() {
    assert_eq!(streets("Calle Mayor 1999 fue"), [("Calle Mayor 1999".into(), Need::Signal)]);
}

#[test]
fn common_nouns_are_not_street_types() {
    assert!(streets("osiedle liczy 15 budynk\u{f3}w").is_empty());
    assert!(streets("Kowalski et al. 2019").is_empty());
    assert!(streets("saldo C/C 1234").is_empty());
}

#[test]
fn english_streets_put_the_number_first() {
    let spans = |s: &str| -> Vec<(String, Need)> {
        let t = Text::new(s);
        usps_streets(&t).into_iter().map(|sp| (t.sub(sp.start, sp.end).to_owned(), sp.need)).collect()
    };
    assert_eq!(spans("Send it to 12 Oak Lane please"), [("12 Oak Lane".into(), Need::Nothing)]);
    assert_eq!(spans("at 221B Baker Street, London"), [("221B Baker Street, London".into(), Need::Nothing)]);
    assert_eq!(spans("the 5 Mile Hiking Trail"), [("5 Mile Hiking Trail".into(), Need::Signal)]);
    assert_eq!(spans("Order 3 Abbey Road posters"), [("3 Abbey Road".into(), Need::Signal)]);
    assert!(spans("100 GB Shared Drive").is_empty(), "a quantity");
    assert!(spans("the 2 Main Street 2019 edition").is_empty(), "a year after the suffix");
}

#[test]
fn the_suffix_gate_needs_a_whole_word() {
    assert!(has_usps_suffix(&Text::new("12 Oak Lane")));
    assert!(has_usps_suffix(&Text::new("12 Oak\nSt.")));
    assert!(!has_usps_suffix(&Text::new("Please Stop, Lanes 4")), "inside words only");
    assert!(!has_usps_suffix(&Text::new("12 oak lane")), "lower case");
    assert_eq!(title_case("st"), "St");
}

#[test]
fn sentence_starts() {
    let t = Text::new("One. Two! Three\nFour");
    assert_eq!(sentence_start(&t, 2), 0);
    assert_eq!(sentence_start(&t, 7), 4);
    assert_eq!(sentence_start(&t, 12), 9);
    assert_eq!(sentence_start(&t, 18), 16);
}
