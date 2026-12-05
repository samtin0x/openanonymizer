//! The decoder and the engine's name filters on synthetic tagger output: no model.
use super::*;
use crate::detectors::{Match, NamePart, NamePartKind, Reason};
use crate::engine::LimitPolicy;
use crate::judge::Scorer;
use crate::Redactor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const G: usize = 0;
const F: usize = 1;
const ORG: usize = 2;
const LOC: usize = 3;
const B: usize = 1;
const I: usize = 2;

const STRICT: NerThresholds = NerThresholds { person: 0.80, org: 0.85 };

/// A token of `start..end` that is `O` on every head but those of `tags`: (head, B or I, its probability, the
/// rest going to O).
fn tok(start: usize, end: usize, tags: &[(usize, usize, f32)]) -> Token {
    let mut probs = vec![[1.0, 0.0, 0.0]; 4];
    for &(h, g, p) in tags {
        probs[h] = [1.0 - p, 0.0, 0.0];
        probs[h][g] = p;
    }
    Token::new(0, start, end, probs)
}

/// The whitespace-separated words of `text` as tokens, the word `k` tagged as `tags` says: (word, head, B or I,
/// probability).
fn words(text: &str, tags: &[(usize, usize, usize, f32)]) -> Tagged {
    let ch: Vec<char> = text.chars().collect();
    let mut spans = vec![];
    let mut i = 0;
    while i < ch.len() {
        if ch[i].is_whitespace() {
            i += 1;
            continue;
        }
        let s = i;
        while i < ch.len() && !ch[i].is_whitespace() {
            i += 1;
        }
        spans.push((s, i));
    }
    let tokens = spans
        .iter()
        .enumerate()
        .map(|(k, &(s, e))| {
            let t: Vec<(usize, usize, f32)> = tags.iter().filter(|x| x.0 == k).map(|&(_, h, g, p)| (h, g, p)).collect();
            tok(s, e, &t)
        })
        .collect();
    Tagged::new(tokens)
}

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn spans(text: &str, tagged: &Tagged, orgs: bool) -> Vec<(usize, usize, &'static str)> {
    decode(&chars(text), tagged, STRICT, orgs).kept.iter().map(|e| (e.start, e.end, e.kind.as_str())).collect()
}

fn part(start: usize, end: usize, kind: NamePartKind) -> NamePart {
    NamePart { start, end, kind }
}

// ---- decoder ------------------------------------------------------------------------------------------------

#[test]
fn a_given_and_a_family_name_make_one_person_with_parts() {
    let text = "Thanks Chris Okeke for it";
    let d = decode(&chars(text), &words(text, &[(1, G, B, 0.95), (2, F, B, 0.90)]), STRICT, false);
    assert_eq!(d.kept.len(), 1);
    let p = &d.kept[0];
    assert_eq!((p.start, p.end, p.kind), (7, 18, EntityKind::Person));
    assert_eq!(p.parts, [part(7, 12, NamePartKind::Given), part(13, 18, NamePartKind::Family)]);
    assert!((p.score - 0.95).abs() < 1e-6, "the best part's score: {}", p.score);
}

#[test]
fn an_i_after_an_o_starts_an_entity() {
    let text = "ask okeke now";
    let d = decode(&chars(text), &words(text, &[(1, F, I, 0.9)]), STRICT, false);
    assert_eq!(d.kept.iter().map(|e| (e.start, e.end)).collect::<Vec<_>>(), [(4, 9)]);
    assert_eq!(d.kept[0].parts, [part(4, 9, NamePartKind::Family)]);
}

#[test]
fn b_then_i_tokens_are_one_entity_with_the_mean_score() {
    // "Okonkwo" in two pieces: B 0.9, I 0.7
    let text = "Mr Okonkwo";
    let tagged = Tagged::new(vec![tok(0, 2, &[]), tok(3, 6, &[(F, B, 0.9)]), tok(6, 10, &[(F, I, 0.7)])]);
    let d = decode(&chars(text), &tagged, STRICT, false);
    assert_eq!(d.entities.len(), 1);
    assert_eq!((d.entities[0].start, d.entities[0].end), (3, 10));
    assert!((d.entities[0].score - 0.8).abs() < 1e-6);
}

#[test]
fn a_token_on_both_name_heads_keeps_the_higher_score_and_given_on_a_tie() {
    let text = "Jordan";
    let higher = Tagged::new(vec![tok(0, 6, &[(G, B, 0.6), (F, B, 0.9)])]);
    assert_eq!(decode(&chars(text), &higher, STRICT, false).kept[0].parts[0].kind, NamePartKind::Family);
    let tie = Tagged::new(vec![tok(0, 6, &[(G, B, 0.9), (F, B, 0.9)])]);
    assert_eq!(decode(&chars(text), &tie, STRICT, false).kept[0].parts[0].kind, NamePartKind::Given);
}

#[test]
fn spans_snap_to_whole_words_and_lose_possessives_and_punctuation() {
    let c = chars("met Kowalski's team. 'Ana' and O'Neil.");
    assert_eq!(snap(&c, 4, 7), Some((4, 12)), "a word piece grows to the word, without the possessive");
    assert_eq!(snap(&c, 21, 26), Some((22, 25)), "quotes go");
    assert_eq!(snap(&c, 31, 33), Some((31, 37)), "an apostrophe inside a name stays, the full stop goes");
    assert_eq!(snap(&chars(" \t "), 0, 3), None, "white space alone is nothing");
    assert_eq!(snap(&c, 4, 4), None, "an empty span is nothing");
    let c = chars("JAMES'S car");
    assert_eq!(snap(&c, 0, 3), Some((0, 5)), "a capital S possessive");
    let c = chars("Ross's");
    assert_eq!(snap(&c, 0, 4), Some((0, 4)));
    let c = chars("'s");
    assert_eq!(snap(&c, 0, 2), Some((1, 2)), "no letter before: not a possessive");
}

#[test]
fn spans_in_scripts_without_spaces_keep_their_token_bounds() {
    let c = chars("王伟说你好");
    assert_eq!(snap(&c, 0, 1), Some((0, 1)));
    assert_eq!(snap(&c, 1, 2), Some((1, 2)));
    let c = chars("田中さんが来た");
    assert_eq!(snap(&c, 0, 2), Some((0, 2)));
    assert!(is_unspaced('王') && is_unspaced('さ') && is_unspaced('김') && is_unspaced('ก'));
    assert!(!is_unspaced('a') && !is_unspaced('é') && !is_unspaced('Я'));
    assert!(is_unspaced('ー') && is_unspaced('々') && is_unspaced('\u{20000}'), "by block, as the reference");
    assert!(is_letter('Ⓐ') && is_letter('ǅ') && !is_letter('\u{301}') && !is_letter('1'));
    assert!(is_word_char('é') && is_word_char('\u{301}') && is_word_char('’') && is_word_char('\u{2010}'));
    assert!(!is_word_char('.') && !is_word_char('1') && !is_word_char(' '));
}

#[test]
fn snapped_pieces_of_one_word_merge_with_the_token_weighted_score() {
    // "Kowalski" read as two B pieces: B(0.9) "Kowal", then B(0.6), I(0.6) "s", "ki"
    let text = "Kowalski";
    let tagged = Tagged::new(vec![tok(0, 5, &[(F, B, 0.9)]), tok(5, 6, &[(F, B, 0.6)]), tok(6, 8, &[(F, I, 0.6)])]);
    let d = decode(&chars(text), &tagged, STRICT, false);
    assert_eq!(d.entities.len(), 1);
    assert_eq!((d.entities[0].start, d.entities[0].end), (0, 8));
    assert!((d.entities[0].score - 0.7).abs() < 1e-6, "(0.9 + 0.6 + 0.6) / 3");
}

#[test]
fn a_particle_between_spaces_joins_the_parts() {
    let text = "Ludwig van Beethoven wrote";
    assert_eq!(spans(text, &words(text, &[(0, G, B, 0.9), (2, F, B, 0.9)]), false), [(0, 20, "PERSON")]);
    let text = "Maria DA Silva";
    assert_eq!(spans(text, &words(text, &[(0, G, B, 0.9), (2, F, B, 0.9)]), false), [(0, 14, "PERSON")]);
    let text = "Maria and Silva";
    assert_eq!(spans(text, &words(text, &[(0, G, B, 0.9), (2, F, B, 0.9)]), false).len(), 2);
}

#[test]
fn a_comma_joins_a_family_name_to_a_following_given_name_only() {
    let text = "Okeke, Chris";
    let t = Tagged::new(vec![tok(0, 5, &[(F, B, 0.9)]), tok(5, 6, &[]), tok(7, 12, &[(G, B, 0.9)])]);
    assert_eq!(spans(text, &t, false), [(0, 12, "PERSON")]);
    let text = "Chris, Okeke";
    let t = Tagged::new(vec![tok(0, 5, &[(G, B, 0.9)]), tok(5, 6, &[]), tok(7, 12, &[(F, B, 0.9)])]);
    assert_eq!(spans(text, &t, false), [(0, 5, "PERSON"), (7, 12, "PERSON")]);
}

#[test]
fn a_line_break_or_a_word_separates_two_people() {
    let text = "Ana\nRuiz";
    assert_eq!(spans(text, &words(text, &[(0, G, B, 0.9), (1, F, B, 0.9)]), false).len(), 2);
    let text = "Ana met Ruiz";
    assert_eq!(spans(text, &words(text, &[(0, G, B, 0.9), (2, F, B, 0.9)]), false).len(), 2);
    let text = "Ana \t Ruiz";
    assert_eq!(spans(text, &words(text, &[(0, G, B, 0.9), (1, F, B, 0.9)]), false), [(0, 10, "PERSON")]);
}

#[test]
fn parts_without_a_gap_or_with_a_hyphen_join() {
    let text = "王伟说";
    let t = Tagged::new(vec![tok(0, 1, &[(F, B, 0.9)]), tok(1, 2, &[(G, B, 0.9)]), tok(2, 3, &[])]);
    let d = decode(&chars(text), &t, STRICT, false);
    assert_eq!((d.kept[0].start, d.kept[0].end), (0, 2));
    assert_eq!(d.kept[0].parts, [part(0, 1, NamePartKind::Family), part(1, 2, NamePartKind::Given)]);
    let text = "王-伟";
    let t = Tagged::new(vec![tok(0, 1, &[(F, B, 0.9)]), tok(1, 2, &[]), tok(2, 3, &[(G, B, 0.9)])]);
    assert_eq!(spans(text, &t, false), [(0, 3, "PERSON")]);
}

#[test]
fn a_person_passes_on_its_best_part_and_organisations_only_when_asked() {
    let text = "Chris Okeke at Acme";
    let t = words(text, &[(0, G, B, 0.85), (1, F, B, 0.6), (3, ORG, B, 0.9)]);
    assert_eq!(spans(text, &t, false), [(0, 11, "PERSON")]);
    assert_eq!(spans(text, &t, true), [(0, 11, "PERSON"), (15, 19, "ORGANIZATION")]);
    let low = words(text, &[(0, G, B, 0.7), (1, F, B, 0.6), (3, ORG, B, 0.84)]);
    let d = decode(&chars(text), &low, STRICT, true);
    assert!(d.kept.is_empty());
    assert_eq!(d.entities.len(), 2, "both are still scored");
}

#[test]
fn the_threshold_is_inclusive() {
    let text = "Okeke";
    let t = words(text, &[(0, F, B, 0.75)]);
    let at = |person| decode(&chars(text), &t, NerThresholds { person, org: 1.0 }, false).kept.len();
    assert_eq!(at(0.75), 1);
    assert_eq!(at(0.750_001), 0);
}

#[test]
fn an_entity_must_beat_every_overlapping_rival_of_the_other_type() {
    // a 10-character person over two organisations: the longer organisation beats it, and it beats the shorter
    // one, which therefore goes too
    let text = "Hal Tanaka Group";
    let t = Tagged::new(vec![
        tok(0, 3, &[(G, B, 0.9), (ORG, B, 0.9)]),
        tok(4, 10, &[(F, B, 0.9), (ORG, I, 0.9)]),
        tok(11, 16, &[(ORG, I, 0.9)]),
    ]);
    assert_eq!(spans(text, &t, true), [(0, 16, "ORGANIZATION")]);
    let t = Tagged::new(vec![tok(0, 3, &[(G, B, 0.9), (ORG, B, 0.9)]), tok(4, 10, &[(F, B, 0.9)])]);
    assert_eq!(spans(text, &t, true), [(0, 10, "PERSON")]);
}

#[test]
fn places_are_scored_but_never_kept() {
    let text = "flying to Lyon";
    let d = decode(&chars(text), &words(text, &[(2, LOC, B, 0.99)]), STRICT, true);
    assert!(d.kept.is_empty());
    assert_eq!(d.entities[0].kind, EntityKind::Location);
}

#[test]
fn of_a_person_and_an_organisation_that_overlap_the_longer_wins_then_the_score_then_the_organisation() {
    let text = "Ford Motor";
    let longer_org = words(text, &[(0, F, B, 0.99), (0, ORG, B, 0.9), (1, ORG, I, 0.9)]);
    assert_eq!(spans(text, &longer_org, true), [(0, 10, "ORGANIZATION")]);
    let text = "Ford";
    let person = words(text, &[(0, F, B, 0.99), (0, ORG, B, 0.9)]);
    assert_eq!(spans(text, &person, true), [(0, 4, "PERSON")]);
    let tie = words(text, &[(0, F, B, 0.9), (0, ORG, B, 0.9)]);
    assert_eq!(spans(text, &tie, true), [(0, 4, "ORGANIZATION")]);
    assert_eq!(spans(text, &tie, false), [(0, 4, "PERSON")], "without organisations the person stays");
}

#[test]
fn only_the_emitted_heads_are_kept_and_heads_are_found_by_name() {
    let text = "Chris at Acme";
    let mut t = words(text, &[(0, G, B, 0.9), (2, ORG, B, 0.9)]);
    t.emit = vec!["GIVEN".into(), "FAMILY".into()];
    assert_eq!(spans(text, &t, true), [(0, 5, "PERSON")]);
    // the same probabilities with the heads in another order
    let mut r = words(text, &[(0, G, B, 0.9), (2, ORG, B, 0.9)]);
    r.heads = vec!["FAMILY".into(), "GIVEN".into(), "ORG".into(), "LOC".into()];
    for tk in &mut r.tokens {
        tk.probs.swap(0, 1);
    }
    assert_eq!(spans(text, &r, true), [(0, 5, "PERSON"), (9, 13, "ORGANIZATION")]);
}

#[test]
fn nothing_tagged_decodes_to_nothing() {
    assert_eq!(decode(&[], &Tagged::default(), STRICT, true), Decoded::default());
    let text = "plain words here";
    assert!(decode(&chars(text), &words(text, &[]), STRICT, true).entities.is_empty());
}

// ---- engine -------------------------------------------------------------------------------------------------

/// A judge that confirms nothing.
#[derive(Debug)]
struct NoJudge;

impl Scorer for NoJudge {
    fn score(&self, inputs: &[String]) -> Result<Vec<f32>, Error> {
        Ok(vec![0.0; inputs.len()])
    }
}

/// The tags of a word: (head, B or I, probability).
type WordTags = Vec<(usize, usize, f32)>;
/// A word and its tags, as written in a test.
type WordEntry<'a> = (&'static str, &'a [(usize, usize, f32)]);

/// A tagger that tags the words of a fixed table: each word (split at white space, with trailing `.,!?` left out
/// of the token) gets its heads' B probability, and counts its calls.
#[derive(Debug, Default)]
struct WordTagger {
    table: Vec<(&'static str, WordTags)>,
    complete: Option<bool>,
    calls: AtomicUsize,
}

impl WordTagger {
    fn new(table: &[WordEntry<'_>]) -> WordTagger {
        WordTagger { table: table.iter().map(|(w, t)| (*w, t.to_vec())).collect(), ..WordTagger::default() }
    }
}

impl Tagger for WordTagger {
    fn tag(&self, text: &str) -> Result<Tagged, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let ch: Vec<char> = text.chars().collect();
        let mut tokens = vec![];
        let mut i = 0;
        while i < ch.len() {
            if ch[i].is_whitespace() {
                i += 1;
                continue;
            }
            let s = i;
            while i < ch.len() && !ch[i].is_whitespace() {
                i += 1;
            }
            let mut e = i;
            while e > s + 1 && ".,!?".contains(ch[e - 1]) {
                e -= 1;
            }
            let word: String = ch[s..e].iter().collect();
            let tags = self.table.iter().find(|(w, _)| *w == word).map_or(&[][..], |(_, t)| &t[..]);
            tokens.push(tok(s, e, tags));
        }
        let mut t = Tagged::new(tokens);
        t.complete = self.complete.unwrap_or(true);
        Ok(t)
    }
}

fn redactor(tagger: WordTagger) -> (Redactor, Arc<WordTagger>) {
    let tagger = Arc::new(tagger);
    let r = Redactor::builder()
        .mode(Mode::Full)
        .judge(Arc::new(NoJudge))
        .tagger(Arc::clone(&tagger) as Arc<dyn Tagger>)
        .names_model(NamesModel::Auto)
        .today(crate::Date::new(2026, 1, 15).unwrap())
        .build();
    (r, tagger)
}

fn names() -> WordTagger {
    WordTagger::new(&[
        ("Kelechi", &[(G, B, 0.97)]),
        ("Okeke", &[(F, B, 0.95)]),
        ("Acme", &[(ORG, B, 0.95)]),
        ("Corp", &[(ORG, I, 0.95)]),
    ])
}

fn found(r: &Redactor, text: &str) -> Vec<(usize, usize, String, Reason)> {
    r.analyze(text).unwrap().matches.into_iter().map(|m| (m.start, m.end, m.kind, m.reason)).collect()
}

#[test]
fn full_mode_adds_the_tagger_s_people_with_their_parts() {
    let (r, _) = redactor(names());
    let text = "Thanks Kelechi Okeke for the update";
    let ms = r.analyze(text).unwrap().matches;
    assert_eq!(ms.len(), 1);
    assert_eq!((ms[0].start, ms[0].end, ms[0].kind.as_str(), ms[0].reason), (7, 20, "PERSON", Reason::Model));
    assert_eq!(ms[0].parts, [part(7, 14, NamePartKind::Given), part(15, 20, NamePartKind::Family)]);
    let json = r.redact_text_json(text).unwrap();
    assert!(json.contains(r#""parts":[[7,14,"given"],[15,20,"family"]]"#), "{json}");
}

#[test]
fn fast_mode_and_names_model_off_never_tag() {
    let tagger = Arc::new(names());
    let fast = Redactor::builder().tagger(Arc::clone(&tagger) as Arc<dyn Tagger>).names_model(NamesModel::Auto).build();
    let text = "Thanks Kelechi Okeke for the update";
    assert!(fast.analyze(text).unwrap().matches.is_empty());
    assert!(!fast.redact_text_json(text).unwrap().contains("parts"));
    let (r, t) = redactor(names());
    let off = r.to_builder().names_model(NamesModel::Off).build();
    assert!(off.analyze(text).unwrap().matches.is_empty());
    assert_eq!(tagger.calls.load(Ordering::SeqCst) + t.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn full_mode_runs_the_tagger_by_default() {
    let tagger = Arc::new(names());
    let default = Redactor::builder()
        .mode(Mode::Full)
        .judge(Arc::new(NoJudge))
        .tagger(Arc::clone(&tagger) as Arc<dyn Tagger>)
        .build();
    assert_eq!(default.names_model(), NamesModel::Auto);
    let found = default.analyze("Thanks Kelechi Okeke for the update").unwrap().matches;
    assert_eq!(found.iter().map(|m| (m.start, m.end, m.reason)).collect::<Vec<_>>(), [(7, 20, Reason::Model)]);
    assert_eq!(tagger.calls.load(Ordering::SeqCst), 1);
    // a judge without a tagger (a schema 1 model): the judge alone, no error
    let judge_only = Redactor::builder().mode(Mode::Full).judge(Arc::new(NoJudge)).build();
    assert!(judge_only.analyze("Thanks Kelechi Okeke for the update").unwrap().matches.is_empty());
}

#[test]
fn organisations_are_always_reported() {
    let (r, _) = redactor(names());
    let text = "Kelechi works at Acme now";
    assert_eq!(
        found(&r, text),
        [(0, 7, "PERSON".to_owned(), Reason::Model), (17, 21, ORGANIZATION.to_owned(), Reason::Model)]
    );
    let only = r.to_builder().names(false).build();
    assert_eq!(found(&only, text), [(17, 21, ORGANIZATION.to_owned(), Reason::Model)]);
}

#[test]
fn rule_matches_win_over_the_tagger() {
    let tagger = WordTagger::new(&[("chris.okeke@example.com", &[(G, B, 0.99)])]);
    let (r, _) = redactor(tagger);
    let ms = r.analyze("write to chris.okeke@example.com today").unwrap().matches;
    assert_eq!(ms.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(), ["EMAIL"]);
}

#[test]
fn a_name_inside_a_street_name_is_the_street_s() {
    let tagger = WordTagger::new(&[("Baker", &[(F, B, 0.99)])]);
    let (r, _) = redactor(tagger);
    assert!(found(&r, "she lives on Baker Street now").iter().all(|m| m.2 != "PERSON"));
    assert_eq!(found(&r, "ask Baker about it"), [(4, 9, "PERSON".to_owned(), Reason::Model)]);
}

#[test]
fn a_legal_form_makes_an_organisation() {
    // a legal form the rules' organisation finder does not know (Swedish), so the tagger's span is the only one
    let tagger = WordTagger::new(&[("Nordwind", &[(G, B, 0.99)]), ("AB", &[(F, B, 0.99)])]);
    let (r, _) = redactor(tagger);
    let text = "Faktura från Nordwind AB i dag";
    let ms = r.analyze(text).unwrap().matches;
    assert_eq!(ms.len(), 1);
    assert_eq!((ms[0].start, ms[0].end, ms[0].kind.as_str(), ms[0].reason), (13, 24, ORGANIZATION, Reason::Model));
    assert!(ms[0].parts.is_empty());
}

#[test]
fn placeholders_and_role_words_are_vetoed() {
    let tagger = WordTagger::new(&[("[Name]", &[(G, B, 0.99)]), ("Customer", &[(F, B, 0.99)])]);
    let (r, _) = redactor(tagger);
    assert!(found(&r, "Hello [Name] and Customer here").is_empty());
}

#[test]
fn a_common_word_in_lower_case_needs_a_high_score() {
    let low = WordTagger::new(&[("will", &[(G, B, 0.9)])]);
    let (r, _) = redactor(low);
    assert!(found(&r, "will you send it").is_empty());
    let high = WordTagger::new(&[("will", &[(G, B, 0.97)])]);
    let (r, _) = redactor(high);
    assert_eq!(found(&r, "will you send it"), [(0, 4, "PERSON".to_owned(), Reason::Model)]);
    let capital = WordTagger::new(&[("Will", &[(G, B, 0.9)])]);
    let (r, _) = redactor(capital);
    assert_eq!(found(&r, "ask Will about it"), [(4, 8, "PERSON".to_owned(), Reason::Model)]);
}

#[test]
fn generic_organisations_and_calendar_words_are_dropped() {
    let tagger = WordTagger::new(&[("Support", &[(ORG, B, 0.99)]), ("Monday", &[(ORG, B, 0.99)])]);
    let (r, _) = redactor(tagger);
    assert!(found(&r, "ask Support on Monday please").is_empty());
}

#[test]
fn a_title_joins_the_name() {
    let (r, _) = redactor(names());
    // two titles the rules do not take before a name they do not know
    assert_eq!(found(&r, "ask Prof. Dr. Kelechi Okeke today"), [(4, 27, "PERSON".to_owned(), Reason::Model)]);
}

#[test]
fn a_whole_name_found_once_is_masked_again_also_in_lower_case() {
    let tagger = WordTagger::new(&[("Chris", &[(G, B, 0.97)]), ("Okeke", &[(F, B, 0.95)])]);
    let mut t = tagger;
    // the second mention is not tagged
    t.table.push(("chris", vec![]));
    let (r, _) = redactor(t);
    let text = "Chris Okeke called; later chris okeke wrote, and Chris alone";
    let ms = r.analyze(text).unwrap().matches;
    let spans: Vec<(usize, usize)> = ms.iter().map(|m| (m.start, m.end)).collect();
    assert_eq!(spans, [(0, 11), (26, 37), (49, 54)], "the whole name again; 'Chris' alone is tagged itself");
    assert_eq!(ms[1].parts, [part(26, 31, NamePartKind::Given), part(32, 37, NamePartKind::Family)]);
    assert_eq!(ms[1].reason, Reason::Model);
}

#[test]
fn text_without_letters_outside_the_rules_is_not_tagged() {
    let (r, t) = redactor(names());
    r.analyze("ana.ruiz@example.com 2026-01-01 12345").unwrap();
    assert_eq!(t.calls.load(Ordering::SeqCst), 0);
    r.analyze("ana.ruiz@example.com ok").unwrap();
    assert_eq!(t.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_text_tagged_in_part_keeps_its_matches_and_stays_complete() {
    let mut tagger = names();
    tagger.complete = Some(false);
    let (r, _) = redactor(tagger);
    let text = "Thanks Kelechi Okeke, write to ana.ruiz@example.com";
    let want = [(7, 20, "PERSON".to_owned(), Reason::Model), (31, 51, "EMAIL".to_owned(), Reason::Pattern)];
    for policy in [LimitPolicy::Mask, LimitPolicy::Refuse, LimitPolicy::Report] {
        let r = r.to_builder().on_limit(policy).build();
        let (found, stats) = r.analyze_with_stats(text).unwrap();
        assert!(found.complete, "{policy:?}");
        let got: Vec<_> = found.matches.into_iter().map(|m| (m.start, m.end, m.kind, m.reason)).collect();
        assert_eq!(got, want, "{policy:?}");
        assert_eq!(stats.counts.get("ner_incomplete"), Some(&1), "{policy:?}");
        assert!(!r.redact_text_json(text).unwrap().contains("UNSCANNED"), "{policy:?}");
    }
}

#[test]
fn a_model_name_that_covers_a_rule_name_replaces_it() {
    // a given name the rules do not list: they find it after the greeting and its repetition, not the family name
    let (r, _) = redactor(WordTagger::new(&[("Kelechi", &[(G, B, 0.97)]), ("Martin-Leclerc", &[(F, B, 0.95)])]));
    let text = "Dear Kelechi, as discussed with Kelechi Martin-Leclerc, the plan is fine.";
    let fast = Redactor::new().analyze(text).unwrap().matches;
    assert_eq!(fast.iter().map(|m| (m.start, m.end)).collect::<Vec<_>>(), [(5, 12), (32, 39)], "the rules");
    let ms = r.analyze(text).unwrap().matches;
    let got: Vec<_> = ms.iter().map(|m| (m.start, m.end, m.kind.as_str(), m.reason)).collect();
    assert_eq!(got, [(5, 12, "PERSON", fast[0].reason), (32, 54, "PERSON", Reason::Model)]);
    assert_eq!(ms[1].parts, [part(32, 39, NamePartKind::Given), part(40, 54, NamePartKind::Family)]);
    let red = r.redact(text).unwrap().text;
    assert!(!red.contains("Martin") && !red.contains("Kelechi"), "{red}");
}

#[test]
fn a_greeting_then_the_full_name_masks_the_family_name() {
    let (r, _) = redactor(WordTagger::new(&[("Tom", &[(G, B, 0.97)]), ("Hargreaves", &[(F, B, 0.95)])]));
    let red = r.redact("Hi Tom,\nI spoke to Tom Hargreaves about the move.").unwrap().text;
    assert!(!red.contains("Hargreaves") && !red.contains("Tom"), "{red}");
}

#[test]
fn a_name_the_rules_already_mask_is_propagated_in_lower_case() {
    let (r, _) = redactor(WordTagger::new(&[("Olivia", &[(G, B, 0.97)]), ("Bennett", &[(F, B, 0.95)])]));
    let text = "From: Olivia Bennett\nThanks Olivia Bennett for the notes; olivia bennett is copied.";
    let fast = Redactor::new().analyze(text).unwrap().matches;
    assert!(fast.iter().all(|m| m.value == "Olivia Bennett"), "the rules mask only the capitalised name");
    let ms = r.analyze(text).unwrap().matches;
    let lower = ms.iter().find(|m| m.value == "olivia bennett").expect("the lower-case name");
    assert_eq!((lower.kind.as_str(), lower.reason), ("PERSON", Reason::Model));
    assert_eq!(ms.len(), fast.len() + 1, "the rules' matches stay");
}

#[test]
fn a_single_common_word_name_is_not_propagated_in_lower_case() {
    let (r, _) = redactor(WordTagger::new(&[("Will", &[(G, B, 0.97)]), ("Okeke", &[(F, B, 0.95)])]));
    assert_eq!(found(&r, "ask Will, he will know"), [(4, 8, "PERSON".to_owned(), Reason::Model)]);
    let ms = r.analyze("ask Will Okeke, will okeke knows").unwrap().matches;
    assert_eq!(ms.iter().map(|m| (m.start, m.end)).collect::<Vec<_>>(), [(4, 14), (16, 26)], "a whole name is");
}

#[test]
fn names_model_always_needs_a_tagger() {
    let r = Redactor::builder()
        .mode(Mode::Full)
        .judge(Arc::new(NoJudge))
        .names_model(NamesModel::Always)
        .today(crate::Date::new(2026, 1, 15).unwrap())
        .build();
    assert!(matches!(r.try_warm_up(), Err(Error::Judge { .. })));
    assert!(matches!(r.analyze("Thanks Chris"), Err(Error::Judge { .. })));
    // without a tagger, auto finds what the rules find ("Chris" after a closing word)
    let auto = r.to_builder().names_model(NamesModel::Auto).build();
    let off = r.to_builder().names_model(NamesModel::Off).build();
    assert_eq!(auto.analyze("Thanks Chris").unwrap(), off.analyze("Thanks Chris").unwrap());
}

#[test]
fn the_builder_s_thresholds_come_first() {
    let (r, _) = redactor(names());
    let strict = r.to_builder().ner_thresholds(NerThresholds { person: 0.99, org: 0.99 }).build();
    assert!(found(&strict, "Thanks Kelechi Okeke").is_empty());
}

#[test]
fn the_builder_s_thresholds_must_be_probabilities() {
    let (r, _) = redactor(names());
    for bad in [f64::NAN, -0.1, 1.5, f64::INFINITY] {
        for t in [NerThresholds { person: bad, org: 0.5 }, NerThresholds { person: 0.5, org: bad }] {
            let r = r.to_builder().ner_thresholds(t).build();
            assert!(matches!(r.analyze("Thanks Kelechi Okeke"), Err(Error::Judge { .. })), "{t:?}");
        }
    }
    let nan = r.to_builder().ner_thresholds(NerThresholds { person: f64::NAN, org: 0.5 }).build();
    assert!(matches!(nan.try_warm_up(), Err(Error::Judge { .. })));
    let edge = r.to_builder().ner_thresholds(NerThresholds { person: 0.0, org: 1.0 }).build();
    assert!(edge.analyze("Thanks Kelechi Okeke").is_ok());
}

#[test]
fn a_tagger_s_bad_tokens_are_an_error() {
    #[derive(Debug)]
    struct Bad;
    impl Tagger for Bad {
        fn tag(&self, _: &str) -> Result<Tagged, Error> {
            Ok(Tagged::new(vec![tok(0, 99, &[])]))
        }
    }
    let r = Redactor::builder()
        .mode(Mode::Full)
        .judge(Arc::new(NoJudge))
        .tagger(Arc::new(Bad))
        .names_model(NamesModel::Auto)
        .build();
    assert!(matches!(r.analyze("Thanks Chris"), Err(Error::Judge { .. })));
}

#[test]
fn the_detail_holds_the_scored_entities() {
    let (r, _) = redactor(WordTagger::new(&[("Okeke", &[(F, B, 0.6)]), ("Lyon", &[(LOC, B, 0.9)])]));
    let (analysis, detail) = r.analyze_detail("ask Okeke in Lyon").unwrap();
    assert!(analysis.matches.is_empty());
    let kinds: Vec<EntityKind> = detail.entities.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [EntityKind::Person, EntityKind::Location]);
}

#[test]
fn names_model_names_round_trip() {
    for m in [NamesModel::Auto, NamesModel::Always, NamesModel::Off] {
        assert_eq!(NamesModel::from_name(m.as_str()), Some(m));
        assert_eq!(m.to_string(), m.as_str());
    }
    assert_eq!(NamesModel::from_name("sometimes"), None);
    assert_eq!(NamesModel::default(), NamesModel::Auto);
}

#[test]
fn match_parts_are_unchanged_by_the_rules() {
    let m = Match::new(0, 3, "EMAIL", "a@b", Reason::Pattern);
    assert!(m.parts.is_empty());
}
