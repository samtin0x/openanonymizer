//! The word lists of the running-text rules (`rules/names.toml`), folded once on first use.
use crate::detectors::words::Words;
use crate::rules;
use std::sync::LazyLock;

/// The word lists of `rules/names.toml`, folded.
#[derive(Debug)]
pub(crate) struct NameLists {
    /// The given names.
    pub given: Words,
    /// Given names that are also common words, places or brands.
    pub common: Words,
    /// Given names that are also cities, countries, regions or things (a language, a plant).
    pub places: Words,
    /// Cues that also go with a place.
    pub place_cues: Words,
    /// Full names of brands and characters.
    pub brands: Words,
    /// Nouns of places and buildings named after a person, before the name.
    pub named_after: Words,
    /// Place nouns that are also frequent family names.
    pub place_surnames: Words,
    /// Prepositions of place before a place's name.
    pub at_words: Words,
    /// Street nouns in lower case after a name.
    pub street_after: Words,
    /// Stems of place nouns with case endings.
    pub place_stems: Vec<String>,
    /// Saint and title words that are also given names.
    pub saints: Words,
    /// Honorifics after a given name.
    pub post_titles: Words,
    /// Place, building and thing nouns that end a name before them.
    pub place: Words,
    /// Weekdays, months and days.
    pub calendar: Words,
    /// Forms of address before a name.
    pub titles: Words,
    /// Brands after a form of address ("Dr Pepper").
    pub title_brands: Words,
    /// Royal, saint and vessel titles.
    pub royal: Words,
    /// Person cues before a given name.
    pub before: Words,
    /// Person cues after a given name.
    pub after: Words,
    /// Nouns of a person's family, health, documents and belongings.
    pub possessed: Words,
    /// "of", "de", "di": between a possessed noun and a name.
    pub of_words: Words,
    /// Conjunctions between names.
    pub and_words: Words,
    /// English articles before a thing's name.
    pub thing_articles: Words,
    /// Generic mailbox and handle words.
    pub mailbox: Words,
    /// Function words of the languages that capitalise their nouns.
    pub noun_capitals: Words,
}

/// The lists, loaded on first use.
pub(crate) static LISTS: LazyLock<NameLists> = LazyLock::new(|| NameLists {
    given: Words::load_text("names.given"),
    common: Words::load_list("names.given_common"),
    places: Words::load_lists(&["names.given_places", "names.given_things"]),
    place_cues: Words::load_list("names.place_cues"),
    brands: Words::load_list("names.brand_names"),
    named_after: Words::load_list("names.named_after"),
    place_surnames: Words::load_list("names.place_surnames"),
    at_words: Words::load_list("names.at_words"),
    street_after: Words::load_list("names.street_after"),
    place_stems: rules::words::<Vec<String>>("names.place_stems"),
    saints: Words::load_list("names.saint_words"),
    post_titles: Words::load_list("names.post_titles"),
    place: Words::load_list("names.place_nouns"),
    calendar: Words::load_list("names.calendar"),
    titles: Words::load_list("names.titles"),
    title_brands: Words::load_list("names.title_brands"),
    royal: Words::load_list("names.royal"),
    before: Words::load_list("names.before"),
    after: Words::load_list("names.after"),
    possessed: Words::load_list("names.possessed"),
    of_words: Words::load_list("names.of_words"),
    and_words: Words::load_list("names.and_words"),
    thing_articles: Words::load_list("names.thing_articles"),
    mailbox: Words::load_lists(&["names.mailbox_words", "contact.generic", "contact.org", "contact.meta"]),
    noun_capitals: Words::load_list("names.noun_capitals"),
});
