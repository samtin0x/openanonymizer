//! Verdicts of python-stdnum 2.2 on generated values, and the recorded verdicts of the validators it lacks (the
//! frozen gzip-compressed fixture `tests/fixtures/stdnum.jsonl.gz`, see `tests/fixtures/README.md`; random
//! synthetic values, no corpus text). Every line must agree.

use openanonymizer_stdnum::{custom, Date, Scheme};
use std::collections::BTreeMap;
use std::io::Read;

/// A reader of one flat JSON object of string and integer values (the fixture's only shape), so the test needs
/// no JSON library.
struct Cursor {
    chars: Vec<char>,
    pos: usize,
}

impl Cursor {
    fn peek(&self) -> char {
        self.chars[self.pos]
    }

    fn next(&mut self) -> char {
        let c = self.chars[self.pos];
        self.pos += 1;
        c
    }

    fn skip_separators(&mut self) {
        while matches!(self.chars.get(self.pos), Some(' ' | ',' | ':')) {
            self.pos += 1;
        }
    }

    fn string(&mut self) -> String {
        assert_eq!(self.next(), '"');
        let mut out = String::new();
        let mut high_surrogate: Option<u32> = None;
        while self.peek() != '"' {
            match self.next() {
                '\\' => self.escape(&mut out, &mut high_surrogate),
                c => out.push(c),
            }
        }
        self.pos += 1;
        out
    }

    fn escape(&mut self, out: &mut String, high_surrogate: &mut Option<u32>) {
        match self.next() {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'u' => {
                let hex: String = self.chars[self.pos..self.pos + 4].iter().collect();
                self.pos += 4;
                let unit = u32::from_str_radix(&hex, 16).expect("four hex digits");
                if (0xD800..0xDC00).contains(&unit) {
                    *high_surrogate = Some(unit);
                } else if (0xDC00..0xE000).contains(&unit) {
                    let high = high_surrogate.take().expect("lone low surrogate");
                    let code = 0x10000 + ((high - 0xD800) << 10) + (unit - 0xDC00);
                    out.push(char::from_u32(code).expect("a surrogate pair is a code point"));
                } else {
                    out.push(char::from_u32(unit).expect("not a surrogate"));
                }
            }
            other => out.push(other),
        }
    }

    /// A string, or the raw text of a number.
    fn value(&mut self) -> String {
        if self.peek() == '"' {
            return self.string();
        }
        let start = self.pos;
        while !matches!(self.peek(), ',' | '}') {
            self.pos += 1;
        }
        self.chars[start..self.pos].iter().collect::<String>().trim().to_string()
    }
}

fn parse(line: &str) -> BTreeMap<String, String> {
    let mut cursor = Cursor { chars: line.chars().collect(), pos: 0 };
    let mut out = BTreeMap::new();
    assert_eq!(cursor.next(), '{');
    loop {
        cursor.skip_separators();
        if cursor.peek() == '}' {
            return out;
        }
        let key = cursor.string();
        cursor.skip_separators();
        out.insert(key, cursor.value());
    }
}

fn date(s: &str) -> Option<Date> {
    if s == "-" {
        return None;
    }
    let parts: Vec<&str> = s.split('-').collect();
    Some((parts[0].parse().unwrap(), parts[1].parse().unwrap(), parts[2].parse().unwrap()))
}

fn custom_validator(name: &str, s: &str) -> bool {
    match name {
        "luhn" => custom::luhn(s),
        "card" => custom::card(s),
        "card_layout" => custom::card_layout(s),
        "nss_es" => custom::nss_es(s),
        "iban" => custom::iban(s),
        "nie" => custom::nie(s),
        "rfc" => custom::rfc(s),
        "snils" => custom::snils(s),
        "tw_national_id" => custom::tw_national_id(s),
        "jp_my_number" => custom::jp_my_number(s),
        "de_ausweis" => custom::de_ausweis(s),
        "hu_taj" => custom::hu_taj(s),
        "hu_tax_id" => custom::hu_tax_id(s),
        "sa_national_id" => custom::sa_national_id(s),
        "gb_nino" => custom::gb_nino(s),
        "pl_id_card" => custom::pl_id_card(s),
        other => panic!("unknown custom validator {other}"),
    }
}

/// The scheme of a python-stdnum name in the fixture.
fn scheme(name: &str) -> Scheme {
    name.parse().unwrap_or_else(|_| panic!("unknown scheme {name}"))
}

/// Whether the crate agrees with one fixture record, and what it answered.
fn check(record: &BTreeMap<String, String>, today: Date) -> (bool, String) {
    let (kind, name, input, want) = (&record["k"], &record["n"], &record["s"], &record["v"]);
    match kind.as_str() {
        "s" => {
            let got = scheme(name).is_valid_on(input, today);
            (got == (want == "1"), u8::from(got).to_string())
        }
        "b" => {
            let got = scheme(name).birth_date_on(input, today);
            (got == date(want), format!("{got:?}"))
        }
        "c" => {
            let got = custom_validator(name, input);
            (got == (want == "1"), u8::from(got).to_string())
        }
        "a" => {
            let got = custom::acronym_check_on(name, input, today);
            let expected = if want == "-" { None } else { Some(want == "1") };
            (got == expected, format!("{got:?}"))
        }
        other => panic!("unknown kind {other}"),
    }
}

#[test]
fn python_stdnum_parity() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/stdnum.jsonl.gz");
    let file = std::fs::File::open(path).expect("the frozen fixture tests/fixtures/stdnum.jsonl.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).expect("fixture: gzip-compressed UTF-8");
    let mut lines = text.lines();
    let head = parse(lines.next().expect("the fixture starts with its date"));
    let today = date(&head["today"]).expect("a fixture date");
    let mut fails: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for line in lines {
        let record = parse(line);
        let (agrees, got) = check(&record, today);
        let group = format!("{}:{}", record["k"], record["n"]);
        let count = counts.entry(group.clone()).or_default();
        count.0 += 1;
        if !agrees {
            count.1 += 1;
            let shown = fails.entry(group).or_default();
            if shown.len() < 5 {
                shown.push(format!("{:?} python={} rust={got}", record["s"], record["v"]));
            }
        }
    }
    let total: usize = counts.values().map(|c| c.0).sum();
    let bad: usize = counts.values().map(|c| c.1).sum();
    for (group, shown) in &fails {
        eprintln!("{group}: {} of {} differ", counts[group].1, counts[group].0);
        for line in shown {
            eprintln!("    {line}");
        }
    }
    eprintln!("{total} checks, {bad} differ, {} groups", counts.len());
    assert_eq!(bad, 0, "python-stdnum parity failures");
}
