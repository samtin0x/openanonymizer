//! Name-shaped values that are not a person's name: placeholders and specimen names, organisations (a legal form,
//! an organisation or department noun, a domain), job titles and events, role words and greetings alone, and the
//! label words of an empty form.
use super::labels::{words, Label, LABELS, MASKS};
use super::vocab::{collect, contains_any, fold_word, is_han, is_uncased_script, is_unspaced, Words, VOCAB};
use crate::text::chars::is_digit;
use std::sync::LazyLock;

/// Whether `a..b` of `ch` is not a person's name. `after_end` bounds the text after it that is checked for a
/// legal form ("Echeverría, S.L.").
pub(crate) fn not_a_name(ch: &[char], a: usize, b: usize, after_end: usize) -> bool {
    let raw = collect(&ch[a..b]);
    let after = collect(&ch[b..after_end.max(b)]);
    rejected(raw.trim(), &after)
}

/// [`not_a_name`] on a string, with the text after it.
pub(crate) fn rejected(v: &str, after: &str) -> bool {
    if v.is_empty() || v.chars().count() > 60 || v.chars().any(is_digit) {
        return true;
    }
    if v.contains('@') || v.contains("http:") || v.contains("https:") || v.contains("www.") || domain_like(v) {
        return true;
    }
    if placeholder(v) || template(v) {
        return true;
    }
    let voc = &*VOCAB;
    let words: Vec<String> = words(v).map(fold_word).collect();
    let core: Vec<&String> =
        words.iter().filter(|w| !voc.honorifics.has(w) && !voc.honorifics.has(&format!("{w}."))).collect();
    let folded: Vec<char> = fold_word(v).chars().collect();
    if words.first().is_some_and(|w| voc.possessives.has(w)) {
        return true; // "Ihr Bürgeramt", "Your Support Team"
    }
    if core.is_empty()
        || specimen(v, &core)
        || legal_form(v, after)
        || folded.first().is_some_and(|&c| voc.closings.starting(c).any(|p| *p == folded))
    {
        return true;
    }
    let unspaced = v.chars().any(is_unspaced);
    if unspaced && (contains_any(v, &voc.cjk_roles) || department_cjk(v)) {
        return true;
    }
    if voc.cjk_replies.iter().any(|r| v.starts_with(r.as_str())) {
        return true;
    }
    if (unspaced || v.chars().any(is_uncased_script)) && contains_any(v, &voc.thing_cjk) {
        return true;
    }
    if core.len() == 1 && all_caps(v) {
        return true; // one ALL-CAPS word: an acronym, an agency, a product code
    }
    core.iter().any(|w| organisation(w) || voc.job_words.has(w) || voc.event_nouns.has(w))
        || core.iter().all(|w| addressee(w))
        || core.iter().all(|w| LABELS.matching(&Label::new(w)) != 0)
}

fn all_caps(v: &str) -> bool {
    v.chars().count() >= 2
        && !v.chars().any(is_han)
        && !v.chars().any(char::is_lowercase)
        && v.chars().any(char::is_uppercase)
}

/// A collective or role addressee, a greeting, a statistics word or a role noun.
fn addressee(w: &str) -> bool {
    let v = &*VOCAB;
    v.addressees.has(w) || v.greetings.has(w) || v.greeting_times.has(w) || v.stats_nouns.has(w) || role_word(w)
}

/// A role noun of the role, workflow or correspondent label families ("Customer", "Kaupandi"-like nouns).
pub(crate) fn role_word(w: &str) -> bool {
    LABELS.matching(&Label::new(w)) & MASKS.role_nouns != 0
}

/// An organisation, department, office or team noun, alone or inside a compound or a hyphenated word
/// ("Kundenservice", "Personalabteilung", "Plattform-Team").
pub(crate) fn organisation(w: &str) -> bool {
    let v = &*VOCAB;
    if v.org_nouns.has(w) || org_stem(w) {
        return true;
    }
    w.contains('-') && w.split('-').any(|p| v.org_nouns.has(p) || v.job_words.has(p) || org_stem(p))
}

fn org_stem(w: &str) -> bool {
    let n = w.chars().count();
    VOCAB.org_stems.iter().any(|st| {
        let len = st.chars().count();
        (len >= 6 && w.contains(st.as_str()))
            || ((4..6).contains(&len) && n >= len && (w.starts_with(st.as_str()) || w.ends_with(st.as_str())))
    })
}

/// A department name in a script without spaces: a function word (営業, 总务, 영업) or a department ending.
fn department_cjk(v: &str) -> bool {
    let voc = &*VOCAB;
    let s: String = v.chars().filter(|c| !c.is_whitespace()).collect();
    contains_any(&s, &voc.dept_cjk) || voc.dept_cjk_suffixes.iter().any(|x| s.ends_with(x.as_str()))
}

/// A host name: a dot followed by two or more lower-case letters ("Amazon.de", "booking.com").
fn domain_like(v: &str) -> bool {
    let ch: Vec<char> = v.chars().collect();
    (1..ch.len()).any(|i| {
        ch[i] == '.'
            && ch[i - 1].is_alphanumeric()
            && ch[i + 1..].iter().take_while(|c| c.is_alphabetic()).count() >= 2
            && ch[i + 1..].iter().take_while(|c| c.is_alphabetic()).all(|c| c.is_lowercase())
    })
}

/// A placeholder, an empty-form value or a template slot.
pub(crate) fn placeholder_value(v: &str) -> bool {
    placeholder(v) || template(v)
}

/// A placeholder or empty-form value: only blanks and marks (`___`, `□`, `xxx`), or a word such as "n/a",
/// "unknown" or "redacted".
fn placeholder(v: &str) -> bool {
    if v.chars().all(|c| c.is_whitespace() || "_.-–—□☐○〇●×xX*#?…/\\".contains(c)) {
        return true;
    }
    let core = v.trim_matches(|c: char| !c.is_alphanumeric());
    let f = fold_word(core);
    VOCAB.placeholders.has(&f) || (f.chars().count() >= 3 && f.chars().all(|c| c == 'x'))
}

/// A template slot (`{name}`, `[Name]`, `${x}`, `%s`) or an unticked box of a form.
fn template(v: &str) -> bool {
    if ["{{", "${", "%(", "%s"].iter().any(|t| v.contains(t)) {
        return true;
    }
    let ch: Vec<char> = v.chars().collect();
    let slot = ch.iter().enumerate().any(|(i, &c)| {
        "[{<【".contains(c)
            && ch[i + 1..].iter().position(|&d| "]}>】".contains(d)).is_some_and(|k| (1..=22).contains(&k))
    });
    let ticked = v.chars().any(|c| "☑☒■✓✔✅".contains(c));
    slot || (!ticked && v.chars().any(|c| "□☐○◯".contains(c)))
}

/// Whether a first and a last name found in two fields make a specimen name ("Nome: Mario", "Cognome: Rossi").
pub(crate) fn specimen_pair(first: &str, last: &str) -> bool {
    let s = &VOCAB.specimens;
    s.has(&fold_word(&format!("{first} {last}"))) || s.has(&fold_word(&format!("{last} {first}")))
}

/// A specimen name of forms and examples (Max Mustermann, 山田太郎).
fn specimen(v: &str, core: &[&String]) -> bool {
    let s = &VOCAB.specimens;
    let joined = core.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" ");
    s.has(&joined) || s.has(&fold_word(v)) || (v.chars().any(is_han) && unspaced_specimen(s, v))
}

fn unspaced_specimen(s: &Words, v: &str) -> bool {
    let compact: String = v.chars().filter(|c| !c.is_whitespace()).collect();
    s.iter().any(|x| x.chars().filter(|c| !c.is_whitespace()).eq(compact.chars()))
}

/// The letters of a word or phrase without dots and spaces, folded: "S. A." is "sa", "sp. z o.o." is "spzoo".
fn compact(words: &[&str]) -> String {
    fold_word(&words.concat()).chars().filter(|&c| c != '.' && c != ',').collect()
}

/// A legal form among the words: one word, or the last or next one to four words written together. A form of two
/// letters counts only in capitals or with a dot ("SA", "S.A.", not the surname "Sá").
pub(crate) fn legal_form(v: &str, after: &str) -> bool {
    let forms = &VOCAB.legal_forms;
    if contains_any(v, &UNSPACED_FORMS) {
        return true;
    }
    let written = |w: &[&str]| {
        let c = compact(w);
        let joined = w.concat();
        forms.has(&c) && (c.chars().count() >= 3 || joined.contains('.') || !joined.chars().any(char::is_lowercase))
    };
    let own: Vec<&str> = v.split_whitespace().collect();
    if own.iter().any(|w| written(&[w])) {
        return true;
    }
    if (1..=own.len().min(4)).any(|k| own.len() > k && written(&own[own.len() - k..])) {
        return true;
    }
    let next: Vec<&str> = after.trim_start_matches([' ', ',']).split_whitespace().take(4).collect();
    (1..=next.len()).any(|k| written(&next[..k]))
}

/// The legal forms written in scripts without spaces or case (株式会社, 주식회사, בע"מ): found anywhere.
static UNSPACED_FORMS: LazyLock<Vec<String>> = LazyLock::new(|| {
    VOCAB
        .legal_forms
        .iter()
        .filter(|f| f.chars().any(is_unspaced) || f.chars().any(is_uncased_script))
        .cloned()
        .collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_pass() {
        for v in ["Ana Ruiz", "Pieter de Vries", "Jürgen Weiß", "Sá Carneiro", "佐藤健一", "Anne-Marie Leroy"] {
            assert!(!rejected(v, ""), "{v}");
        }
    }

    #[test]
    fn organisations_and_placeholders_are_vetoed() {
        for (v, after) in [
            ("Talleres Mecánicos Hermanos Echeverría", ", S.L."),
            ("Acme Holdings", ""),
            ("Nordwind GmbH", ""),
            ("Plattform-Team", ""),
            ("Vertrieb Süd", ""),
            ("Amazon.de", ""),
            ("営業部", ""),
            ("Customer Service Team", ""),
            ("Max Mustermann", ""),
            ("N/A", ""),
            ("DUO", ""),
            ("Monitoring", ""),
            ("Board Secretary", ""),
        ] {
            assert!(rejected(v, after), "{v}");
        }
    }
}
