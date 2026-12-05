//! Address records by field name: JSON objects ("street": ..., "`postal_code`": ...) and markdown table rows
//! (| Address | ... |). A city, region or postcode is masked only in a record that also holds a street line.
use super::labels::{addressy, place_name, LABEL_STEM};
use super::lexicon::{
    HOUSE_KEYS, NULL_VALUES, POSTAL_KEYS, REGION_KEYS, STREET_KEYS, STREET_NAME_KEYS, STRONG_KEYS, UNIT_KEYS,
    WEAK_KEYS, WHOLE_KEYS, WHOLE_SUFFIX,
};
use super::postal::CA_GLUED;
use crate::detectors::{Match, Reason};
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{all_alphabetic, first_is, has_case, is_all_upper, is_alphanumeric, is_digit, is_upper};
use crate::text::fold::fold;
use crate::text::Text;
use crate::util::{split_ws, trim_ws};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static JSON_PAIR: LazyLock<Rx> = rule!("address.json_pair");
static JSON_ARRAY: LazyLock<Rx> = rule!("address.json_array");
static TABLE_ROW: LazyLock<Rx> = rule!("address.table_row");
static OBJ_KEY: LazyLock<Rx> = rule!("address.obj_key");

/// Which record a value belongs to: the JSON object it sits in (the offset of its `{`, or none at the top level),
/// or the markdown tables of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Record {
    Object(Option<usize>),
    Table,
}

/// One key / value pair of a record.
struct Pair {
    /// The folded key without separators ("addressline1").
    key: String,
    start: usize,
    end: usize,
    json: bool,
}

/// A key without case, accents and separators: `[\W_]` removed from the folded key.
fn normal_key(k: &str) -> String {
    fold(k).chars().filter(|&c| is_alphanumeric(c)).collect()
}

/// A key that holds a whole address ("address", "`home_address`", "lieferadresse"), not an e-mail, IP or web
/// address.
fn whole(k: &str) -> bool {
    WHOLE_KEYS.contains(k)
        || WHOLE_SUFFIX.iter().any(|s| k.ends_with(s.as_str()))
            && !["mail", "ip", "web", "url"].iter().any(|x| k.contains(x))
}

/// A key that holds a street line or a whole address ("street", "`address_line1`", "`domicilio_social`"), not an
/// e-mail / IP / web address or a town of residence ("wohnort").
fn street_key(k: &str) -> bool {
    if STREET_KEYS.contains(k) || whole(k) {
        return true;
    }
    LABEL_STEM.is_match_str(k) && !["mail", "ip", "web", "url", "wohnort", "bostadsort"].iter().any(|x| k.contains(x))
}

/// For each character, the innermost JSON object it sits in; strings are skipped.
fn objects(t: &Text) -> Vec<Option<usize>> {
    let mut owner = Vec::with_capacity(t.len());
    let mut stack: Vec<usize> = vec![];
    let (mut in_str, mut esc) = (false, false);
    for (i, &c) in t.chars().iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
        } else if c == '{' {
            stack.push(i);
        } else if c == '}' {
            stack.pop();
        }
        owner.push(stack.last().copied());
    }
    owner
}

fn has_digit(s: &str) -> bool {
    s.chars().any(is_digit)
}

fn is_null(v: &str) -> bool {
    NULL_VALUES.contains(&trim_ws(v).to_lowercase())
}

/// A region value: a short code ("TX", "SP") or a capitalised name, not a status ("`verificacion_pendiente`") or a
/// department ("Risk & Audit").
fn region(v: &str) -> bool {
    let v = trim_ws(v);
    if v.is_empty() || v.chars().any(|c| is_digit(c) || "_@/&".contains(c)) {
        return false;
    }
    if v.chars().count() <= 3 {
        return all_alphabetic(v.chars());
    }
    split_ws(v).len() <= 4 && !is_all_upper(v.chars()) && (first_is(v, is_upper) || !has_case(v))
}

/// A flat / floor / house-number value ("3B", "Apt 2D"), not an organisational unit.
fn unit_value(v: &str) -> bool {
    has_digit(v) || trim_ws(v).chars().count() <= 12
}

/// The key / value pairs of the JSON objects and markdown tables of `t`.
fn pairs(t: &Text) -> Vec<Pair> {
    let s = t.as_str();
    let mut out = vec![];
    let mut add = |rx: &Rx, json: bool| {
        for m in rx.find_all(t, 0, t.len()) {
            let (Some((ka, kb)), Some((a, b))) = (m.group(1), m.group(2)) else { continue };
            if b > a {
                out.push(Pair { key: normal_key(t.sub(ka, kb)), start: a, end: b, json });
            }
        }
    };
    if s.contains("\":") || s.contains("\" :") {
        add(&JSON_PAIR, true);
    }
    if s.contains('|') {
        add(&TABLE_ROW, false);
    }
    out
}

/// The address fields of the JSON records and markdown tables of `t`.
pub(super) fn structured_addresses(t: &Text) -> Vec<Match> {
    let keyed = pairs(t);
    if keyed.is_empty() {
        return vec![];
    }
    let is_json = keyed.iter().any(|p| p.json);
    let address_objects = if is_json { address_objects(t) } else { HashSet::new() };
    if !has_address_keys(&keyed) && address_objects.is_empty() {
        return vec![];
    }
    let records = Records::new(t, &keyed, is_json, address_objects);
    let with_street = records.with_street(t, &keyed);
    keyed
        .iter()
        .filter(|p| records.is_address_field(t, p, &with_street))
        .map(|p| Match::new(p.start, p.end, "ADDRESS", t.sub(p.start, p.end).to_lowercase(), Reason::Structured))
        .collect()
}

/// The ends of the objects held under an address key: `"residential_address": {"full": ..., "postal_code": ...}`.
fn address_objects(t: &Text) -> HashSet<usize> {
    OBJ_KEY
        .find_all(t, 0, t.len())
        .into_iter()
        .filter(|m| m.group(1).is_some_and(|(a, b)| street_key(&normal_key(t.sub(a, b)))))
        .map(|m| m.end - 1)
        .collect()
}

/// Whether the keys can make an address record: two strong address keys, a whole-address key, or a street-name
/// key with a house-number key ("vejnavn" + "husnr", "straatnaam" + "huisnummer").
fn has_address_keys(keyed: &[Pair]) -> bool {
    let strong: Vec<&str> =
        keyed.iter().map(|p| p.key.as_str()).filter(|k| STRONG_KEYS.contains(*k) || whole(k)).collect();
    let named_number =
        keyed.iter().any(|p| STREET_NAME_KEYS.contains(&p.key)) && keyed.iter().any(|p| HOUSE_KEYS.contains(&p.key));
    strong.len() >= 2 || strong.iter().any(|k| whole(k)) || named_number
}

/// The record (JSON object or table row) of every pair.
struct Records {
    /// The innermost JSON object around each position (empty for tables).
    owner: Vec<Option<usize>>,
    by_pair: HashMap<(usize, usize), Record>,
    address_objects: HashSet<usize>,
}

impl Records {
    fn new(t: &Text, keyed: &[Pair], is_json: bool, address_objects: HashSet<usize>) -> Self {
        let owner = if is_json { objects(t) } else { vec![] };
        let by_pair = keyed
            .iter()
            .map(|p| {
                let r = if p.json && p.start < owner.len() { Record::Object(owner[p.start]) } else { Record::Table };
                ((p.start, p.end), r)
            })
            .collect();
        Records { owner, by_pair, address_objects }
    }

    fn of(&self, p: &Pair) -> Record {
        self.by_pair[&(p.start, p.end)]
    }

    fn in_address_object(&self, r: Record) -> bool {
        matches!(r, Record::Object(Some(o)) if self.address_objects.contains(&o))
    }

    /// The records with a street or address-line value: a city, region or postcode alone is not an address.
    fn with_street(&self, t: &Text, keyed: &[Pair]) -> HashSet<Record> {
        let mut out: HashSet<Record> = HashSet::new();
        for p in keyed {
            let v = t.sub(p.start, p.end);
            if street_key(&p.key)
                && !is_null(v)
                && (has_digit(v) || addressy(v, false, false) || STREET_NAME_KEYS.contains(&p.key) && place_name(v))
            {
                out.insert(self.of(p));
            }
        }
        if !self.owner.is_empty() {
            // "line": ["90 Orchard Close", "Flat 5"]: a street value held in an array
            for m in JSON_ARRAY.find_all(t, 0, t.len()) {
                let (Some((ka, kb)), Some((a, b))) = (m.group(1), m.group(2)) else { continue };
                if STREET_KEYS.contains(&normal_key(t.sub(ka, kb))) && has_digit(t.sub(a, b)) {
                    out.insert(Record::Object(self.owner[a]));
                }
            }
        }
        for p in keyed {
            if self.in_address_object(self.of(p)) && has_digit(t.sub(p.start, p.end)) {
                out.insert(self.of(p));
            }
        }
        out
    }

    /// Whether the value of `p` is part of an address: a street line, or an address field of a record with a
    /// street.
    fn is_address_field(&self, t: &Text, p: &Pair, with_street: &HashSet<Record>) -> bool {
        let v = t.sub(p.start, p.end);
        if is_null(v) {
            return false;
        }
        let k = p.key.as_str();
        // a street-line value: under a street / address key, or under any key of an object held by an address key
        // ("residential_address": {"full": "Calle Olmo 4, 3º"}) when it carries a number
        let line = whole(k) || STREET_KEYS.contains(k) || self.in_address_object(self.of(p)) && has_digit(v);
        if line && addressy(v, false, false) {
            return true;
        }
        let keyed_field =
            STRONG_KEYS.contains(k) || WEAK_KEYS.contains(k) || STREET_NAME_KEYS.contains(k) && place_name(v);
        keyed_field
            && with_street.contains(&self.of(p))
            && !(REGION_KEYS.contains(k) && !region(v) || UNIT_KEYS.contains(k) && !unit_value(v))
            && !(POSTAL_KEYS.contains(k) && !has_digit(v) && !CA_GLUED.is_match_str(&v.replace(' ', "")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(s: &str) -> Vec<String> {
        let t = Text::new(s);
        structured_addresses(&t).into_iter().map(|m| t.sub(m.start, m.end).to_owned()).collect()
    }

    #[test]
    fn json_address_records() {
        let rec =
            r#"{"name": "A", "street": "Calle Olmo 4", "city": "Toledo", "postal_code": "45001", "country": "ES"}"#;
        assert_eq!(found(rec), ["Calle Olmo 4", "Toledo", "45001"]);
        assert!(found(r#"{"city": "Toledo", "country": "ES"}"#).is_empty(), "a city alone");
        let nested = r#"{"residential_address": {"full": "Calle Olmo 4, 3", "note": "back door"}}"#;
        assert_eq!(found(nested), ["Calle Olmo 4, 3"]);
        assert_eq!(found(r#"{"vejnavn": "Strandvejen", "husnr": "12"}"#), ["Strandvejen", "12"]);
    }

    #[test]
    fn region_and_unit_values_are_checked() {
        let rec =
            r#"{"address": "12 Oak Lane", "state": "verificacion_pendiente", "unit": "Nucleo Operativo Reparto"}"#;
        assert_eq!(found(rec), ["12 Oak Lane"]);
        assert!(region("TX") && region("Nueva Esperanza") && !region("RISK & AUDIT"));
    }

    #[test]
    fn markdown_table_rows() {
        let table = "| Field | Value |\n|---|---|\n| Address | 12 Oak Lane |\n| City | Leeds |\n";
        assert_eq!(found(table), ["12 Oak Lane", "Leeds"]);
    }
}
