//! ORGANIZATION: names of companies and organisations. They are not personal data, but a company's name can point
//! to a person (a sole trader, a small firm), so the finder always runs.
//!
//! - A capitalised name before a legal form: "Northwind Traders Ltd", "Acme, Inc.", "Müller & Söhne `GmbH`", "Banco
//!   Exemplo S.A.", "Rossi S.p.A.", "Smith & Co.". The name is one to six capitalised words, with "&", "and", "of",
//!   "de" and the like between them; a capitalised opening word of the sentence ("The", "At", "Bei") is left out.
//! - The organisation a corporate e-mail domain names, where the text writes that name with a capital: "Acme" with
//!   `@acme.com`, "Bramblewick Prints" with `@bramblewick-prints.co.uk`. Free and consumer mail domains (gmail.com,
//!   web.de, orange.fr ...) name no organisation.
//!
//! The word lists are in `rules/org.toml`.
use crate::cues::Cues;
use crate::detectors::words::{fold_into, one_space, tokens, LowerWords, Tok, Words};
use crate::detectors::{Detector, Match, Reason, SpanIndex};
use crate::text::Text;
use std::sync::LazyLock;

/// The entity type of an organisation's name.
pub const ORGANIZATION: &str = "ORGANIZATION";

/// The most words of a name before a legal form.
const MAX_NAME_WORDS: usize = 6;
/// The most words of a legal form ("`GmbH` & Co. KG", "S.A. de C.V.").
const MAX_FORM_WORDS: usize = 5;

struct OrgLists {
    forms: Words,
    forms_lower: Words,
    dotted: Words,
    lead: Words,
    joiners: Words,
    free_mail: Words,
    second_level: Words,
}

static LISTS: LazyLock<OrgLists> = LazyLock::new(|| OrgLists {
    forms: Words::load_list("org.forms"),
    forms_lower: Words::load_list("org.forms_lower"),
    dotted: Words::load_list("org.dotted"),
    lead: Words::load_list("org.lead"),
    joiners: Words::load_list("org.joiners"),
    free_mail: Words::load_list("org.free_mail"),
    second_level: Words::load_list("org.second_level"),
});

/// The organisation finder.
#[derive(Debug)]
pub struct Organizations;

impl Detector for Organizations {
    fn name(&self) -> &'static str {
        "orgs"
    }

    fn find(&self, text: &Text, _cues: &Cues, taken: &[Match]) -> Vec<Match> {
        organizations(text, taken)
    }
}

/// The organisation names of `text`, none overlapping `taken`.
fn organizations(text: &Text, taken: &[Match]) -> Vec<Match> {
    let ch = text.chars();
    let toks = tokens(ch);
    let mut spans = before_forms(ch, &toks);
    spans.extend(from_domains(ch, &toks, taken));
    spans.sort_unstable_by_key(|&(a, b)| (a, std::cmp::Reverse(b)));
    let fixed = SpanIndex::new(taken.iter().map(|m| (m.start, m.end)));
    let mut out: Vec<Match> = vec![];
    for (a, b) in spans {
        if b <= a || fixed.overlaps(a, b) || out.last().is_some_and(|m| m.end > a) {
            continue;
        }
        out.push(Match::new(a, b, ORGANIZATION, text.sub(a, b), Reason::Context));
    }
    out
}

/// The legal form starting at word `k`: its last word and its end (a final dot included).
fn legal_form(ch: &[char], toks: &[Tok], k: usize) -> Option<(usize, usize)> {
    let l = &*LISTS;
    let mut compact = String::new();
    let mut buf = String::new();
    let mut best = None;
    let mut prev_end = toks.get(k)?.s;
    for j in k..toks.len().min(k + MAX_FORM_WORDS) {
        let t = toks[j];
        let gap = &ch[prev_end..t.s];
        let joined = !gap.is_empty() || (prev_end > 0 && ch[prev_end - 1] == '.');
        if j > k && (!joined || !gap.iter().all(|&c| matches!(c, ' ' | '.' | '&'))) {
            break;
        }
        fold_into(&mut buf, &ch[t.s..t.e]);
        compact.push_str(&buf.replace(['\'', '-'], ""));
        let end = if ch.get(t.e) == Some(&'.') { t.e + 1 } else { t.e };
        if l.forms.has(&compact) && ch.get(end).is_none_or(|c| !c.is_alphanumeric()) {
            let written = &ch[toks[k].s..end];
            let dotted = written.contains(&'.');
            let caps = !written.iter().any(|c| c.is_lowercase());
            let n = compact.chars().count();
            let ok = match compact.as_str() {
                "co" | "ev" => dotted,
                _ if n <= 2 => caps || dotted,
                // "Inc.", "INC", "plc"; not "inc." (including)
                _ => caps || ch[toks[k].s].is_uppercase() || l.forms_lower.has(&compact),
            };
            if ok {
                // a final dot is the form's own only in an abbreviation ("Inc.", "S.A."), else the sentence's
                // ("... Söhne GmbH. Die Lieferung")
                let own = end == t.e || written[..written.len() - 1].contains(&'.') || l.dotted.has(&compact);
                best = Some((j, if own { end } else { t.e }));
            }
        }
        prev_end = end;
        if compact.chars().count() > 16 {
            break;
        }
    }
    best
}

/// "Northwind Traders Ltd": the capitalised words before a legal form.
fn before_forms(ch: &[char], toks: &[Tok]) -> Vec<(usize, usize)> {
    let l = &*LISTS;
    let mut out = vec![];
    let mut buf = String::new();
    let mut k = 1;
    while k < toks.len() {
        let Some((last, end)) = legal_form(ch, toks, k) else {
            k += 1;
            continue;
        };
        // the name: back over capitalised words and joiners; a comma may stand before the form
        let mut first = None;
        let mut j = k;
        let mut words = 0;
        let mut next_start = toks[k].s;
        while j > 0 && words < MAX_NAME_WORDS {
            let p = toks[j - 1];
            if out.last().is_some_and(|&(_, e)| p.s < e) {
                break; // the name of the organisation before it ("Paris SA and Lisbon Lda.")
            }
            let gap: String = ch[p.e..next_start].iter().collect();
            let allowed = matches!(gap.as_str(), " " | " & " | "\u{a0}") || (j == k && gap == ", ");
            if !allowed {
                break;
            }
            fold_into(&mut buf, &ch[p.s..p.e]);
            if ch[p.s].is_uppercase() {
                first = Some(j - 1);
                words += 1;
            } else if !(l.joiners.has(&buf) && first.is_some()) {
                break;
            }
            next_start = p.s;
            j -= 1;
        }
        let Some(mut f) = first else {
            k = last + 1;
            continue;
        };
        // drop an opening word of the sentence that is not part of the name ("The", "At", "Bei")
        while f < k {
            fold_into(&mut buf, &ch[toks[f].s..toks[f].e]);
            if !l.lead.has(&buf) {
                break;
            }
            f += 1;
        }
        // a joiner may not open the name
        while f < k && !ch[toks[f].s].is_uppercase() {
            f += 1;
        }
        if f < k {
            out.push((toks[f].s, end));
        }
        k = last + 1;
    }
    out
}

/// The organisation label of an e-mail domain: the label before the top-level domain (or before a second-level
/// label: "acme.co.uk"), unless it is a free or consumer mail domain.
fn org_label(domain: &str) -> Option<String> {
    let l = &*LISTS;
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    let mut i = labels.len() - 2;
    if i > 0 && l.second_level.has(labels[i]) && labels[labels.len() - 1].len() == 2 {
        i -= 1;
    }
    let label = labels[i].to_lowercase();
    (label.chars().count() >= 3 && !l.free_mail.has(&label) && label.chars().all(|c| c.is_alphanumeric() || c == '-'))
        .then_some(label)
}

/// "Acme" with `@acme.com`: one to three capitalised words whose letters are the domain's label.
fn from_domains(ch: &[char], toks: &[Tok], taken: &[Match]) -> Vec<(usize, usize)> {
    let mut labels: Vec<String> = taken
        .iter()
        .filter(|m| m.kind == "EMAIL")
        .filter_map(|m| m.value.rsplit_once('@').and_then(|(_, d)| org_label(d)))
        .map(|l| l.replace('-', ""))
        .collect();
    labels.sort_unstable();
    labels.dedup();
    if labels.is_empty() {
        return vec![];
    }
    let lower = LowerWords::default();
    let mut out = vec![];
    let mut buf = String::new();
    for k in 0..toks.len() {
        if !ch[toks[k].s].is_uppercase() {
            continue;
        }
        let mut joined = String::new();
        let mut prev_end = toks[k].s;
        for j in k..toks.len().min(k + 3) {
            let t = toks[j];
            if j > k && (!one_space(ch, prev_end, t.s) || !ch[t.s].is_uppercase()) {
                break;
            }
            fold_into(&mut buf, &ch[t.s..t.e]);
            joined.push_str(&buf.replace(['\'', '-'], ""));
            prev_end = t.e;
            if labels.binary_search(&joined).is_ok() {
                // a word inside an address, a host name or a URL is not the name in the text
                let host_after = matches!(ch.get(t.e), Some('@' | '/'))
                    || (ch.get(t.e) == Some(&'.') && ch.get(t.e + 1).is_some_and(|c| c.is_alphanumeric()));
                // a name of one word that the text also writes in lower case is a common word ("Order now" and
                // "place an order" with hello@order.de)
                let common = j == k && lower.has(ch, &buf);
                if !host_after && !common && !(toks[k].s > 0 && matches!(ch[toks[k].s - 1], '@' | '.' | '/')) {
                    let form = toks.get(j + 1).is_some_and(|n| matches!(ch[t.e..n.s], [' '] | [',', ' ']));
                    let end = form.then(|| legal_form(ch, toks, j + 1)).flatten().map_or(t.e, |(_, e)| e);
                    out.push((toks[k].s, end));
                }
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orgs(s: &str, emails: &[&str]) -> Vec<String> {
        let t = Text::new(s);
        let taken: Vec<Match> = emails
            .iter()
            .map(|e| {
                let a = t.char_index(s.find(e).unwrap());
                Match::new(a, a + e.chars().count(), "EMAIL", *e, Reason::Pattern)
            })
            .collect();
        organizations(&t, &taken).into_iter().map(|m| m.value).collect()
    }

    #[test]
    fn names_before_legal_forms() {
        assert_eq!(orgs("The contract with Northwind Traders Ltd ends.", &[]), ["Northwind Traders Ltd"]);
        assert_eq!(orgs("Acme, Inc. and Müller & Söhne GmbH signed.", &[]), ["Acme, Inc.", "Müller & Söhne GmbH"]);
        assert_eq!(orgs("Banco Exemplo S.A. paga; Rossi S.p.A. no.", &[]), ["Banco Exemplo S.A.", "Rossi S.p.A."]);
        assert_eq!(orgs("At Smith & Co. we bake.", &[]), ["Smith & Co."]);
        assert_eq!(orgs("Talleres Pérez S.L.", &[]), ["Talleres Pérez S.L."]);
        assert!(orgs("his blood type is AB and he likes co ops", &[]).is_empty());
        assert!(orgs("Call Co Durham", &[]).is_empty(), "Co without a dot");
    }

    #[test]
    fn names_of_corporate_domains() {
        assert_eq!(orgs("Acme will invoice you. Contact anna@acme.com", &["anna@acme.com"]), ["Acme"]);
        assert_eq!(
            orgs("Bramblewick Prints sent it (jo@bramblewick-prints.co.uk)", &["jo@bramblewick-prints.co.uk"]),
            ["Bramblewick Prints"]
        );
        assert!(orgs("Gmail is down: anna@gmail.com", &["anna@gmail.com"]).is_empty(), "free mail");
        assert!(orgs("write to anna@acme.com", &["anna@acme.com"]).is_empty(), "the name is not in the text");
        assert!(orgs("Order now from hello@order.de, or place an order by phone.", &["hello@order.de"]).is_empty());
        // the name as the last word of the text
        assert_eq!(orgs("Write to info@zalando.de; I like Zalando", &["info@zalando.de"]), ["Zalando"]);
    }

    #[test]
    fn one_organisation_per_legal_form() {
        assert_eq!(orgs("Our suppliers are Paris SA and Lisbon Lda. today.", &[]), ["Paris SA", "Lisbon Lda."]);
        // the sentence's full stop after a form that is no abbreviation is left out
        assert_eq!(orgs("Wir bestellen bei Hansen & Söhne GmbH. Die Lieferung kommt.", &[]), ["Hansen & Söhne GmbH"]);
        assert_eq!(orgs("Acme Inc. Paris SA. Lisbon S.A. end", &[]), ["Acme Inc.", "Paris SA", "Lisbon S.A."]);
    }
}
