//! Name words found once, masked wherever they occur again in the same text (and in every message of a chat
//! request): the given and family names of the names found, of e-mail display names (`"Sarah Jones"
//! <sarah@acme.com>`), and of e-mail local parts and handles shaped like names (`sarah.jones`, `sarah_jones`,
//! `sarahj`, and `sjones` when the text writes "S... Jones").
//!
//! Each word is a span of its own and a run of them is one span ("Sarah", "Jones", "Sarah Jones"). An occurrence must
//! be written with a capital; a word that is also a common word or a place ("Will", "Grace", "Charlotte"), or that
//! the text writes in lower case, is masked only inside a sentence, never at its start. The family name of a name
//! found in running text is masked only in a run with another name word, or alone in a person context ("thanks
//! Haugen", "Haugen said"): alone it is often a brand or a place ("Henry Ford", "Ford Motor").
use super::labels::label_word;
use super::prose::{one_space, sentence_start, title_case, Prose, TextWords, Tok, LISTS};
use super::shape::name_prefix;
use super::veto::{organisation, rejected, role_word};
use super::vocab::{collect, fold_into, fold_word, VOCAB};
use crate::detectors::{Match, SpanIndex};
use crate::matching::hash::{FxMap, FxSet};
use crate::text::Text;

/// The shortest name word that is looked for alone.
const MIN_WORD: usize = 3;

/// Where a name word may stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stand {
    /// Only right after another name word, in a run, or alone in a person context: the family name of a name found
    /// in running text ("Ford" of "Henry Ford"), and its given name when that is also a place ("Florence" of
    /// "Florence Pugh").
    InRun,
    /// Alone too, but only inside a sentence and when the text never writes it in lower case: a given name that is
    /// also a common word or a place ("Will", "Grace", "Charlotte").
    Weak,
    /// Alone, anywhere.
    Alone,
}

/// The name words to look for, folded, each with where it may stand (looked up once per capitalised word of a
/// text, so a map: the cost stays linear in the text, whatever the number of names).
#[derive(Debug, Default)]
pub(crate) struct NameWords {
    words: FxMap<String, Stand>,
}

/// The pairs of capitalised words the texts write next to each other (one space between them, or an initial's dot
/// and a space), folded: "sarah jones", and with the first word's initial, "s jones". A local part is confirmed
/// with a lookup.
#[derive(Debug, Default)]
pub(crate) struct NamePairs(FxSet<String>);

impl NamePairs {
    /// The pairs of the texts (each with its words).
    pub(crate) fn of<'a>(texts: impl IntoIterator<Item = (&'a Text, &'a TextWords)>) -> NamePairs {
        let mut set = FxSet::default();
        let (mut fa, mut fb) = (String::new(), String::new());
        for (text, words) in texts {
            let ch = text.chars();
            for w in words.toks.windows(2) {
                let (a, b) = (w[0], w[1]);
                let initial = a.e == a.s + 1;
                let gap = if initial && ch.get(a.e) == Some(&'.') { a.e + 1 } else { a.e };
                if !one_space(ch, gap, b.s) || !ch[a.s].is_uppercase() || !title_case(ch, b.s, b.e) {
                    continue;
                }
                fold_into(&mut fa, &ch[a.s..a.e]);
                fold_into(&mut fb, &ch[b.s..b.e]);
                if let Some(i) = fa.chars().next().filter(|_| !initial) {
                    set.insert(format!("{i} {fb}"));
                }
                set.insert(format!("{fa} {fb}"));
            }
        }
        NamePairs(set)
    }

    /// Whether the texts write the folded `b` right after the folded `a` (a word or an initial).
    fn has(&self, a: &str, b: &str) -> bool {
        !self.0.is_empty() && self.0.contains(&format!("{a} {b}"))
    }
}

/// Whether a folded word may stand for a person when it occurs alone: not a title, particle, label, greeting, role,
/// job, organisation, place or mailbox word.
fn name_word(f: &str) -> bool {
    let v = &*VOCAB;
    let l = &*LISTS;
    f.chars().count() >= MIN_WORD
        && f.chars().all(|c| c.is_alphabetic() || c == '-' || c == '\'')
        && !v.honorifics.has(f)
        && !v.particles.has(f)
        && !v.greetings.has(f)
        && !v.greeting_times.has(f)
        && !v.addressees.has(f)
        && !v.speaker_roles.has(f)
        && !v.job_words.has(f)
        && !v.org_nouns.has(f)
        && !v.event_nouns.has(f)
        && !v.placeholders.has(f)
        && !l.place.has(f)
        && !l.calendar.has(f)
        && !l.mailbox.has(f)
        && !l.titles.has(f)
        && !l.royal.has(f)
        && !label_word(f)
        && !role_word(f)
        && !organisation(f)
}

impl NameWords {
    pub(crate) fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether `name` is one word, written with a capital, that is looked for and is also a noun of a place ("Park",
    /// "Hall"): its occurrences are left to `occurrences`, which skips them in a place's name.
    pub(crate) fn covers(&self, name: &str) -> bool {
        if name.contains(char::is_whitespace) || !name.chars().any(char::is_uppercase) {
            return false;
        }
        let f = fold_word(name);
        self.words.contains_key(f.as_str()) && (LISTS.place_surnames.has(&f) || LISTS.named_after.has(&f))
    }

    /// Whether `name` is one word that stands alone only in a person context ("Porsche" of "Ferdinand Porsche"): an
    /// occurrence of it alone is no name elsewhere ("Porsche 911"), so it is not repeated.
    pub(crate) fn in_run_only(&self, name: &str) -> bool {
        !name.contains(char::is_whitespace) && self.words.get(fold_word(name).as_str()) == Some(&Stand::InRun)
    }

    /// Add a folded word that may stand as `stand` says, or less: a given name that is also a place or a common word
    /// only inside a sentence.
    fn add(&mut self, folded: String, stand: Stand) {
        if name_word(&folded) {
            let cap = if LISTS.places.has(&folded) || LISTS.common.has(&folded) { Stand::Weak } else { Stand::Alone };
            let stand = stand.min(cap);
            let e = self.words.entry(folded).or_insert(stand);
            *e = (*e).max(stand);
        }
    }

    /// The words of a found name, written in a script with letter case, from its first given name of the list on
    /// (a role or label word before it is no name: "Müdür Selim Aydın"), and in "Jones, Sarah" the family names
    /// before the comma too. A name found in a strong context (`strong`: a labelled field, a letter, a chat speaker,
    /// a display name) or after a title adds every word to stand alone, and a name without a given name of the list
    /// adds its words only then, with at most three words. A name found in running text adds its given names before
    /// the last word to stand alone and its other words only in a run: a family name is often a brand or a place,
    /// and may be a given name too ("Henry Ford", "Ford Motor"; "George Washington", "flights to Washington").
    pub(crate) fn add_name(&mut self, name: &str, strong: bool) {
        let (family, rest) = match name.split_once(',') {
            Some((f, r)) => (Some(f), r),
            None => (None, name),
        };
        let words: Vec<&str> = rest
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
            .filter(|w| !w.is_empty())
            .collect();
        let titled = words.first().is_some_and(|w| {
            let f = fold_word(w);
            VOCAB.honorifics.has(&f) || LISTS.titles.has(&f)
        });
        let strong = strong || titled;
        let first = match words.iter().position(|w| LISTS.given.has(&fold_word(w))) {
            Some(i) => i,
            None if strong && words.len() <= 3 => 0,
            None => return,
        };
        let mut parts: Vec<&str> = words[first..].to_vec();
        if first == 0 {
            if let Some(f) = family {
                parts.extend(f.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphabetic())));
            }
        }
        let last = parts.len().saturating_sub(1);
        for (i, w) in parts.into_iter().enumerate() {
            let ch: Vec<char> = w.chars().collect();
            if ch.len() >= MIN_WORD && (title_case(&ch, 0, ch.len()) || all_caps(&ch)) {
                let f = fold_word(w);
                // the last word of a name of several words is its family name, even when it is also a given name;
                // a given name that is also a place stands alone only when the context was strong ("Florence Pugh
                // moves to Florence")
                let given = LISTS.given.has(&f) && (i < last || last == 0) && !LISTS.places.has(&f);
                let stand = if strong || given { Stand::Alone } else { Stand::InRun };
                self.add(f, stand);
            }
        }
    }

    /// The name parts of an e-mail local part or a handle (`@` and trailing digits dropped), from a given name of
    /// the list: the given name (`sarah`, `sarah.jones`), a given name with an initial (`sarahj`, not a plural
    /// mailbox such as `roses`), and the other parts when they are given names too (`anna.maria`) or when the
    /// texts write them as a family name, right after that given name or its initial ("Sarah Jones", "S. Jones").
    /// Without a given name of the list, the family name of `sjones` or `s.jones` when the texts write "S. Jones"
    /// or "Sarah Jones". A part the texts never write after the given name is no name ("lisa.cloud", "max.release").
    pub(crate) fn add_handle(&mut self, handle: &str, pairs: &NamePairs) {
        let h = handle.trim_start_matches('@').trim_end_matches(|c: char| c.is_ascii_digit()).to_lowercase();
        let given = |p: &str| p.chars().count() >= 2 && LISTS.given.has(&fold_word(p)) && !LISTS.mailbox.has(p);
        let parts: Vec<&str> = h.split(['.', '_', '-']).filter(|p| !p.is_empty()).collect();
        if parts.iter().any(|p| !p.chars().all(char::is_alphabetic)) || parts.is_empty() || parts.len() > 4 {
            return;
        }
        if parts.len() >= 2 {
            if given(parts[0]) {
                self.add(fold_word(parts[0]), Stand::Alone);
                for p in &parts[1..] {
                    if given(p) {
                        self.add(fold_word(p), Stand::Alone);
                    } else {
                        self.add_confirmed(parts[0], p, pairs);
                    }
                }
            } else if parts[0].chars().count() == 1 && parts.len() == 2 {
                self.add_confirmed(parts[0], parts[1], pairs);
            }
            return;
        }
        let w = parts[0];
        let n = w.chars().count();
        if given(w) {
            self.add(fold_word(w), Stand::Alone);
            return;
        }
        let cut = |k: usize| w.char_indices().nth(k).map_or(w.len(), |(i, _)| i);
        if n >= 4 && !w.ends_with('s') && given(&w[..cut(n - 1)]) {
            self.add(fold_word(&w[..cut(n - 1)]), Stand::Alone); // sarahj
            return;
        }
        if n >= 4 {
            self.add_confirmed(&w[..cut(1)], &w[cut(1)..], pairs); // sjones
        }
    }

    /// Add the family name `last` when the texts write it with a capital next to `first`: right after the given
    /// name or its initial ("Sarah Jones", "S. Jones"), or right before the given name ("Kertész Hanna", in the
    /// languages that write the family name first).
    fn add_confirmed(&mut self, first: &str, last: &str, pairs: &NamePairs) {
        let (first, last) = (fold_word(first), fold_word(last));
        if last.chars().count() < MIN_WORD || LISTS.mailbox.has(&last) || LISTS.places.has(&last) {
            return;
        }
        if pairs.has(&first, &last) || (first.chars().count() > 1 && pairs.has(&last, &first)) {
            self.add(last, Stand::Alone);
        }
    }

    /// Every occurrence of the words in `text`, none overlapping `fixed`: runs of words separated by one space are
    /// one span. A family name alone is no name before a capitalised word that is not a name word or before a number
    /// ("Ford Motor", "Porsche 911"), and no word is a name before a place, building or organisation word, after a
    /// royal title, an English "the" or a noun of a place named after a person.
    pub(crate) fn occurrences(&self, text: &Text, words: &TextWords, fixed: &SpanIndex) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = vec![];
        if self.words.is_empty() {
            return out;
        }
        let ch = text.chars();
        let (toks, lower) = (&words.toks[..], &words.lower);
        let mut prose = Prose::new(ch, words);
        let mut buf = String::new();
        for (k, t) in toks.iter().enumerate() {
            let end = possessive_end(ch, *t);
            if !ch[t.s].is_uppercase() || !(title_case(ch, t.s, end) || (all_caps(&ch[t.s..end]) && end - t.s >= 4)) {
                continue;
            }
            fold_into(&mut buf, &ch[t.s..end]);
            let Some(&stand) = self.words.get(buf.as_str()) else { continue };
            if fixed.overlaps(t.s, end) {
                continue;
            }
            let in_run = out.last().is_some_and(|last| one_space(ch, last.1, t.s));
            if stand == Stand::InRun && !in_run && !prose.alone_in_person_context(k) {
                continue;
            }
            if stand == Stand::Weak && (sentence_start(ch, t.s) || lower.has(ch, &collect(&ch[t.s..end]))) {
                continue;
            }
            if !in_run && self.before_other_word(ch, toks, k, end, &mut buf) {
                continue;
            }
            if !in_run && self.after_place_word(ch, toks, k, &mut buf) {
                continue;
            }
            if next_is_thing(ch, toks, k, end, &mut buf) || prose.thing_before(k) {
                continue;
            }
            match out.last_mut() {
                Some(last) if in_run => last.1 = end,
                _ => out.push((t.s, end)),
            }
        }
        out
    }

    /// Whether the word `k` is a noun of a place that is also a family name ("Park", "Hall") and follows a capitalised
    /// word that is no name word, or a possessive: it ends a place's name ("Hyde Park", "Albert Hall", "Regent's
    /// Park").
    fn after_place_word(&self, ch: &[char], toks: &[Tok], k: usize, buf: &mut String) -> bool {
        let l = &*LISTS;
        if !(l.place_surnames.has(buf) || l.named_after.has(buf)) {
            return false;
        }
        let Some(p) = k.checked_sub(1).map(|p| toks[p]) else { return false };
        if !one_space(ch, p.e, toks[k].s) || !ch[p.s].is_uppercase() {
            return false;
        }
        fold_into(buf, &ch[p.s..possessive_end(ch, p)]);
        possessive_end(ch, p) < p.e || !self.words.contains_key(buf.as_str())
    }

    /// Whether the word `k` (ending at `end`) is followed, after one space, by a number or by a capitalised word that
    /// is no name word: it is part of another proper noun ("Ford Motor", "Porsche 911").
    fn before_other_word(&self, ch: &[char], toks: &[Tok], k: usize, end: usize, buf: &mut String) -> bool {
        if ch.get(end) != Some(&' ') {
            return false;
        }
        if ch.get(end + 1).is_some_and(char::is_ascii_digit) {
            return true;
        }
        let Some(n) = toks.get(k + 1).filter(|n| n.s == end + 1 && ch[n.s].is_uppercase()) else { return false };
        fold_into(buf, &ch[n.s..possessive_end(ch, *n)]);
        !self.words.contains_key(buf.as_str())
    }
}

fn all_caps(ch: &[char]) -> bool {
    ch.iter().any(|c| c.is_alphabetic()) && !ch.iter().any(|c| c.is_lowercase())
}

/// The end of a word without a possessive "'s".
fn possessive_end(ch: &[char], t: Tok) -> usize {
    if t.e >= t.s + 4 && matches!(ch[t.e - 2], '\'' | '’') && ch[t.e - 1] == 's' {
        t.e - 2
    } else {
        t.e
    }
}

/// Whether a place, building or organisation word or `&` follows the word `k` ("Jones Street", "Berg & Co.").
fn next_is_thing(ch: &[char], toks: &[Tok], k: usize, end: usize, buf: &mut String) -> bool {
    if ch[end..].starts_with(&[' ', '&']) {
        return true;
    }
    let Some(n) = toks.get(k + 1) else { return false };
    if !one_space(ch, end, n.s) || !ch[n.s].is_uppercase() {
        return false;
    }
    fold_into(buf, &ch[n.s..n.e]);
    LISTS.place.has(buf) || VOCAB.org_nouns.has(buf) || VOCAB.legal_forms.has(buf)
}

/// Whether a word of a display name rules it out as a person's: an acronym of two or three capitals ("CI Bot",
/// "HR Team"), or a mailbox, team, role or organisation word ("Bot", "Support", "Billing").
fn not_a_name_part(w: &str) -> bool {
    let n = w.chars().count();
    let f = fold_word(w.trim_end_matches('.'));
    if (2..=3).contains(&n) && w.chars().all(char::is_uppercase) {
        return true;
    }
    if VOCAB.particles.has(&f) || f.chars().count() < MIN_WORD {
        return false;
    }
    !name_word(&f) && !LISTS.given.has(&f)
}

/// The display name before an e-mail address: `Sarah Jones <sarah@acme.com>`, `"Jones, Sarah" <...>`, `Sarah
/// (sarah@acme.com)`. A name of one word must be a given name of the list; a name that is the address's domain
/// ("Zalando <info@zalando.de>") is a brand.
pub(crate) fn display_names(text: &Text, taken: &[Match]) -> Vec<(usize, usize)> {
    let ch = text.chars();
    let mut out = vec![];
    for m in taken.iter().filter(|m| m.kind == "EMAIL") {
        let mut i = m.start;
        if i == 0 || !matches!(ch[i - 1], '<' | '(' | '[') {
            continue;
        }
        i -= 1;
        while i > 0 && ch[i - 1] == ' ' {
            i -= 1;
        }
        let b = i;
        let (a, quoted) = if i > 0 && matches!(ch[i - 1], '"' | '\'' | '”') {
            let Some(q) = (0..i - 1).rev().take(60).find(|&k| matches!(ch[k], '"' | '\'' | '“')) else { continue };
            (q + 1, true)
        } else {
            let a = (0..i).rev().take(60).find(|&k| "\n\t:;,<>|".contains(ch[k])).map_or(0, |k| k + 1);
            (a, false)
        };
        let b = if quoted { b - 1 } else { b };
        let a = (a..b).find(|&k| ch[k] != ' ').unwrap_or(b);
        if a >= b {
            continue;
        }
        let parts: Vec<(usize, usize)> = if quoted && ch[a..b].contains(&',') {
            let c = (a..b).find(|&k| ch[k] == ',').unwrap_or(b);
            vec![(a, c), ((c + 1..b).find(|&k| ch[k] != ' ').unwrap_or(b), b)]
        } else {
            vec![(a, b)]
        };
        let shaped = parts.iter().all(|&(x, y)| x < y && name_prefix(ch, x, y).is_some_and(|(_, e)| e == y));
        let name = collect(&ch[a..b]);
        let words: Vec<&str> = name.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).collect();
        if !shaped || words.is_empty() || words.len() > 4 || rejected(&name, "") {
            continue;
        }
        if words.len() == 1 && !LISTS.given.has(&fold_word(words[0])) {
            continue;
        }
        if words.iter().any(|w| not_a_name_part(w)) {
            continue;
        }
        let domain = m.value.rsplit('@').next().unwrap_or("").to_lowercase();
        let joined: String = words.concat().to_lowercase();
        if domain.split('.').any(|label| label.replace('-', "") == joined) {
            continue;
        }
        out.push((a, b));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::Reason;

    fn occ(words: &NameWords, s: &str) -> Vec<String> {
        let t = Text::new(s);
        words
            .occurrences(&t, &TextWords::of(t.chars()), &SpanIndex::new(std::iter::empty()))
            .into_iter()
            .map(|(a, b)| t.sub(a, b).to_owned())
            .collect()
    }

    #[test]
    fn the_words_of_a_name_are_masked_alone_and_together() {
        let mut w = NameWords::default();
        w.add_name("Dr. Sarah Jones", false);
        assert_eq!(occ(&w, "Sarah Jones called. Later Sarah wrote to Ms Jones."), ["Sarah Jones", "Sarah", "Jones"]);
        assert!(occ(&w, "sarah jones").is_empty(), "lower case");
    }

    #[test]
    fn common_words_only_inside_a_sentence() {
        let mut w = NameWords::default();
        w.add_name("Will Turner", false);
        assert_eq!(occ(&w, "Will you call? I asked Will Turner and Will agreed."), ["Will Turner", "Will"]);
        let mut w = NameWords::default();
        w.add_name("Grace Hopper", false);
        assert!(occ(&w, "There is a grace period. Ask Grace.").is_empty(), "the text uses it as a word");
    }

    #[test]
    fn family_names_of_running_text_names_only_in_runs() {
        let mut w = NameWords::default();
        for n in ["Henry Ford", "George Washington", "Florence Pugh", "Ferdinand Porsche"] {
            w.add_name(n, false);
        }
        let s = "Today Ford sells trucks. Ford Motor agrees. Flights to Washington. Florence's museums. The Porsche \
                 911. Henry said yes, and so did Henry Ford.";
        assert_eq!(occ(&w, s), ["Henry", "Henry Ford"]);
        let mut w = NameWords::default();
        w.add_name("Ford, Henry", true);
        w.add_name("Florence Pugh", true);
        assert_eq!(occ(&w, "Then Ford called. Ford Motor too. We met Florence."), ["Ford", "Florence"]);
    }

    fn pairs(s: &str) -> NamePairs {
        let t = Text::new(s);
        NamePairs::of([(&t, &TextWords::of(t.chars()))])
    }

    #[test]
    fn handles_and_local_parts() {
        let p = pairs("From S. Jones: Jones will call. Sarah Smith and Tom wrote.");
        let mut w = NameWords::default();
        w.add_handle("sjones", &p);
        w.add_handle("info", &p);
        assert_eq!(occ(&w, "Jones will call."), ["Jones"]);
        let mut w = NameWords::default();
        w.add_handle("sarah.smith84", &p);
        w.add_handle("@tom_b", &p);
        assert_eq!(occ(&w, "Sarah and Smith met Tom."), ["Sarah", "Smith", "Tom"]);
        let mut w = NameWords::default();
        w.add_handle("support.team", &p);
        w.add_handle("sales", &p);
        assert!(w.is_empty());
    }

    #[test]
    fn parts_the_text_never_writes_after_the_given_name_are_no_names() {
        let p = pairs("Cloud Run is down. Release 4.2 is out. London is rainy.");
        let mut w = NameWords::default();
        for h in ["lisa.cloud", "lisa.london", "@max.release", "roses", "guys"] {
            w.add_handle(h, &p);
        }
        assert_eq!(occ(&w, "Cloud Run is down, said Lisa. Release 4.2 is out. London is rainy."), ["Lisa"]);
        assert!(occ(&w, "Bring Rose Wine and Guy ropes.").is_empty(), "plural mailboxes");
        let p = pairs("Lisa Cloud wrote the plan.");
        let mut w = NameWords::default();
        w.add_handle("lisa.cloud", &p);
        assert_eq!(occ(&w, "Ask Cloud about it."), ["Cloud"]);
    }

    #[test]
    fn display_names_before_an_address() {
        let s = "From: \"Sarah Jones\" <sarah.jones@acme.com>\nTo: Zalando <info@zalando.de>, Tom <tom@x.org>";
        let t = Text::new(s);
        let ms: Vec<Match> = ["sarah.jones@acme.com", "info@zalando.de", "tom@x.org"]
            .iter()
            .map(|e| {
                let a = t.char_index(s.find(e).unwrap());
                Match::new(a, a + e.chars().count(), "EMAIL", *e, Reason::Pattern)
            })
            .collect();
        let got: Vec<&str> = display_names(&t, &ms).into_iter().map(|(a, b)| t.sub(a, b)).collect();
        assert_eq!(got, ["Sarah Jones", "Tom"]);
    }
}
