use super::*;

fn names(s: &str) -> Vec<String> {
    let t = Text::new(s);
    prose_names(&t, &TextWords::of(t.chars())).into_iter().map(|(a, b)| t.sub(a, b).to_owned()).collect()
}

#[test]
fn a_given_name_before_a_surname() {
    assert_eq!(names("Helen Achterberg, 52, retired last week."), ["Helen Achterberg"]);
    assert_eq!(names("Yesterday María del Pilar Ibarra signed."), ["María del Pilar Ibarra"]);
    assert_eq!(names("Our guest was Owen T. Marsh today."), ["Owen T. Marsh"]);
    assert_eq!(names("We met Harriet O'Driscoll's brother."), ["Harriet O'Driscoll"]);
}

#[test]
fn a_title_before_a_name() {
    assert_eq!(names("Seen today by Dr. Quayle, dermatology."), ["Quayle"]);
    assert_eq!(names("Bitte rufen Sie Frau Lindqvist an."), ["Lindqvist"]);
    assert!(names("A can of Dr Pepper.").is_empty());
    assert!(names("Turn left at Oak Dr Smith Road.").is_empty(), "a street");
}

#[test]
fn a_given_name_alone_needs_a_person_context() {
    assert_eq!(names("Thanks, Anna! See you."), ["Anna"]);
    assert_eq!(names("I talked to Tom yesterday."), ["Tom"]);
    assert_eq!(names("Rafael won't join the call."), ["Rafael"]);
    assert_eq!(names("Harriet's visa expires soon."), ["Harriet"]);
    assert_eq!(names("Hablé con Lucía ayer."), ["Lucía"]);
    assert!(names("Anna Karenina is a novel by Tolstoy.").len() <= 1);
    assert_eq!(names("Paolo is here.").len(), 1);
    assert!(names("The Anna exhibit opens.").is_empty());
}

#[test]
fn common_words_places_and_brands_are_not_names() {
    assert!(names("May I ask a question?").is_empty());
    assert!(names("Will you send it?").is_empty());
    assert!(names("Grace Period ends on Friday.").is_empty());
    assert!(names("We flew to Paris and Jordan in May.").is_empty());
    assert!(names("Victoria Station is closed.").is_empty());
    assert!(names("The Florence Nightingale Museum reopens in spring.").is_empty());
    assert!(names("King Charles visited Santa Lucia.").is_empty());
    assert!(names("Ask Alexa to play music.").is_empty());
    assert_eq!(names("Yesterday I met Will Smith."), ["Will Smith"]);
}
