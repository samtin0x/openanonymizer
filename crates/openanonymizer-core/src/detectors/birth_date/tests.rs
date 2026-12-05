//! Tests of the date-of-birth finder: labels, birth verbs, birthdays, table columns and ages in several
//! languages, and the dates it leaves alone.

use super::*;
use openanonymizer_stdnum::Date;

const TODAY: Date = (2026, 1, 15);

/// The birth dates `find` reports in `s`, as (text, reason).
fn births(s: &str) -> Vec<(String, &'static str)> {
    let t = Text::new(s);
    let cues = Cues::new(&t, TODAY, false);
    find(&t, &cues).into_iter().map(|m| (m.value, m.reason.as_str())).collect()
}

fn ctx(v: &str) -> Vec<(String, &'static str)> {
    vec![(v.to_owned(), "context")]
}

#[test]
fn an_unlabelled_date_is_not_a_birth_date() {
    assert!(births("The meeting moved to 14.03.1982 after the storm.").is_empty());
    assert!(births("Invoice date: 14.03.1982").is_empty());
    let t = Text::new("Invoice 14.03.1982");
    assert!(find(&t, &Cues::new(&t, TODAY, true)).is_empty(), "the strict rule switches add nothing");
}

#[test]
fn labels_in_several_languages() {
    assert_eq!(births("Date of birth: 14.03.1982"), ctx("14.03.1982"));
    assert_eq!(births("DOB 03/14/1982"), ctx("03/14/1982"));
    assert_eq!(births("Geburtsdatum: 14. März 1982"), ctx("14. März 1982"));
    assert_eq!(births("fecha de nacimiento 14 de marzo de 1982"), ctx("14 de marzo de 1982"));
    assert_eq!(births("data ur. 14.03.1982 r."), ctx("14.03.1982 r."));
    assert_eq!(births("Née le 14/03/1982 à Lyon"), ctx("14/03/1982"));
    assert_eq!(births("生年月日：1982年3月14日"), ctx("1982年3月14日"));
    assert_eq!(births("생년월일 1982년 3월 14일"), ctx("1982년 3월 14일"));
    assert_eq!(births("जन्म तिथि: 14.03.1982"), ctx("14.03.1982"));
}

#[test]
fn the_french_ne_needs_its_accent() {
    assert!(births("Il ne le 14/03/1982 pas").is_empty(), "the negation 'ne' folds to the same letters");
}

#[test]
fn a_label_must_stay_in_the_date_field() {
    assert!(births("Date of birth. We met on 14.03.1982").is_empty(), "a sentence end in between");
    assert!(births("date of birth, name: Ana, joined: 14.03.1982").is_empty(), "another field key in between");
    let far = format!("Date of birth {} 14.03.1982", "x".repeat(70));
    assert!(births(&far).is_empty(), "too far");
    assert_eq!(births("Date of birth? 14.03.1982"), ctx("14.03.1982"), "a question before a short answer");
}

#[test]
fn structured_keys_and_json_pairs() {
    assert_eq!(births("dob=1982-03-14"), ctx("1982-03-14"));
    assert_eq!(births(r#"{"fecha_nacimiento": "14/03/1982"}"#), ctx("14/03/1982"));
    assert_eq!(births(r#"{"label": "Date of birth", "value": "1982-03-14"}"#), ctx("1982-03-14"));
}

#[test]
fn a_label_ending_the_line_above_a_speaker_answer() {
    assert_eq!(births("Agent: date of birth?\nCustomer: 14-03-1982"), ctx("14-03-1982"));
    assert_eq!(births("Date of birth:\n14.03.1982"), ctx("14.03.1982"));
}

#[test]
fn a_label_of_an_organisation_does_not_count() {
    assert!(births("the birth date of the company: 14.03.1982").is_empty());
}

#[test]
fn birth_verbs_before_after_and_around() {
    assert_eq!(births("She was born on 14 March 1982 in Porto."), ctx("14 March 1982"));
    assert_eq!(births("Nació el 14 de marzo de 1982."), ctx("14 de marzo de 1982"));
    assert_eq!(births("14.03.1982 geboren in Graz"), ctx("14.03.1982"));
    assert_eq!(births("Narodil se 14.03.1982 v Brně."), ctx("14.03.1982"));
    assert_eq!(births("1982年3月14日生まれ"), ctx("1982年3月14日"));
    assert_eq!(births("wurde am 14.03.1982 in Wien geboren"), ctx("14.03.1982"), "the verb is split around it");
}

#[test]
fn a_verb_after_the_date_must_be_in_its_clause() {
    assert!(births("On 14.03.1982 we left. Born again later.").is_empty());
    assert!(births("14.03.1982, then I moved; born ready").is_empty());
}

#[test]
fn organisations_and_things_are_not_born() {
    assert!(births("The company was born on 14.03.1982.").is_empty());
    assert!(births("Our choir was born on 14 March 1982.").is_empty());
    assert!(births("Die Firma wurde am 14.03.1982 geboren.").is_empty());
    assert_eq!(
        births("Shop opened. | She was born on 14.03.1982"),
        ctx("14.03.1982"),
        "a field mark ends the organisation's clause"
    );
}

#[test]
fn a_cue_in_a_quoted_title_does_not_count() {
    assert!(births("We sang 'Born to Run' on 14.03.1982.").is_empty());
    assert_eq!(births(r#"{"born": "14.03.1982"}"#), ctx("14.03.1982"), "a quoted field name is a key");
}

#[test]
fn a_birthday_date_must_be_a_year_old() {
    assert_eq!(births("My birthday is 14.03.1982"), ctx("14.03.1982"));
    assert!(births("My birthday party is on 10.01.2026").is_empty(), "this year");
    assert_eq!(births("My birthday party was on 10.01.2025"), ctx("10.01.2025"), "last year");
    assert!(births("The project's birthday is 14.03.1982").is_empty());
}

#[test]
fn table_columns_headed_by_a_birth_label() {
    let csv = "name;city;date of birth\nAna Ruiz;Porto;14.03.1982\nLi Wei;Graz;02.11.1990";
    assert_eq!(births(csv), vec![("14.03.1982".to_owned(), "structured"), ("02.11.1990".to_owned(), "structured")]);
    let piped = "| name | b. |\n| Ana | 14.03.1982 |";
    assert_eq!(births(piped), vec![("14.03.1982".to_owned(), "structured")], "a birth abbreviation header");
    let fixed = "name      city      geboren\nAna Ruiz  Porto     14.03.1982";
    assert_eq!(births(fixed), vec![("14.03.1982".to_owned(), "structured")], "fixed-width columns");
    assert!(births("name;city;joined\nAna;Porto;14.03.1982").is_empty(), "another column");
    assert!(births("name;dob\n\nAna;14.03.1982").is_empty(), "a blank line ends the block");
}

#[test]
fn a_key_value_line_is_not_a_table_row() {
    assert_eq!(births("date of birth;city\n14.03.1982;Porto"), ctx("14.03.1982"));
    assert!(births("date of birth;city\njoined: 14.03.1982;Porto").is_empty());
}

#[test]
fn a_dialogue_answer_to_a_birth_date_question() {
    assert_eq!(births("Q: What is your date of birth please\nA: 14.03.1982"), ctx("14.03.1982"));
    assert_eq!(births("When were you born\n\n- 14.03.1982"), ctx("14.03.1982"), "over a blank line");
    assert!(births("What is your date of birth\nA: we moved on 14.03.1982 to Porto").is_empty());
}

#[test]
fn personal_details_with_an_old_enough_date() {
    assert_eq!(births("Personal details: Ana Ruiz, 14.03.1982"), ctx("14.03.1982"));
    assert!(births("Personal details: Ana Ruiz, 14.03.2020").is_empty(), "less than ten years old");
    assert!(births("Personal details: Ana Ruiz. Visit on 14.03.1982").is_empty(), "a sentence end");
}

#[test]
fn an_age_that_agrees_with_the_date() {
    assert_eq!(births("Ana, 43 years old, 14.03.1982"), vec![("14.03.1982".to_owned(), "context")]);
    assert_eq!(births("Ana (Alter: 44) 01.01.1982"), ctx("01.01.1982"));
    assert!(births("Ana, 30 years old, 14.03.1982").is_empty(), "the age does not agree");
}

#[test]
fn every_candidate_is_judged_on_its_own() {
    let s = "Date of birth: 14.03.1982, issued 02.05.2010";
    assert_eq!(births(s), ctx("14.03.1982"));
}

#[test]
fn short_or_digitless_texts_have_no_dates() {
    assert!(births("DOB:").is_empty());
    assert!(births("born in March").is_empty());
}
