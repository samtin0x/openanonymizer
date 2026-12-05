use super::*;
use crate::detectors::Categories;

const TODAY: openanonymizer_stdnum::Date = (2026, 1, 15);

fn people(s: &str, taken: &[Match]) -> Vec<(String, String)> {
    let t = Text::new(s);
    let cues = Cues::new(&t, TODAY, false).with_categories(Categories::default());
    Persons.find(&t, &cues, taken).into_iter().map(|m| (m.kind, m.value)).collect()
}

fn values(s: &str) -> Vec<String> {
    people(s, &[]).into_iter().map(|(_, v)| v).collect()
}

#[test]
fn a_title_before_a_name_joins_it() {
    let ch: Vec<char> = "Gentile Dott. Rossi".chars().collect();
    assert_eq!(with_titles(&ch, 14), 8);
    let ch: Vec<char> = "Senior Rossi".chars().collect();
    assert_eq!(with_titles(&ch, 7), 7, "not a title");
}

#[test]
fn a_name_repeats_as_a_whole_and_word_by_word() {
    let text = "Signed by: Anna Berg\nAnna Berg agreed. Anna called Berg & Co.";
    assert_eq!(values(text), ["Anna Berg", "Anna Berg", "Anna"], "Berg & Co. is a company");
}

#[test]
fn a_bare_name_of_one_word_needs_a_person_in_the_text() {
    assert!(values("Name: Ana\nRoom: 4").is_empty());
    assert_eq!(values("Name: Ana\nAge: 34"), ["Ana"], "an age field describes a person");
    let id = Match::new(20, 29, "ES_DNI", "48213067F", Reason::Checksum);
    assert_eq!(people("Name: Ana\nDNI:     48213067F", &[id]).len(), 1, "a personal identifier");
}

#[test]
fn a_name_ends_at_a_digit_a_label_or_the_line() {
    assert_eq!(values("Patient: Ana Ruiz 0612 345 678"), ["Ana Ruiz"]);
    assert_eq!(values("Patient: Ana Ruiz\nWard 4"), ["Ana Ruiz"]);
    assert_eq!(values("申请人：邓宇航　性别：男"), ["邓宇航"]);
}

#[test]
fn spans_taken_by_other_finders_stay_theirs() {
    let email = Match::new(6, 25, "EMAIL", "ana.ruiz@example.org", Reason::Pattern);
    assert!(people("From: ana.ruiz@example.org\nTo: Bo", &[email]).is_empty());
}

#[test]
fn the_finder_is_off_without_names() {
    let t = Text::new("Patient: Ana Ruiz");
    let off = Categories { names: false, ..Categories::default() };
    let cues = Cues::new(&t, TODAY, false).with_categories(off);
    assert!(Persons.find(&t, &cues, &[]).is_empty());
}
