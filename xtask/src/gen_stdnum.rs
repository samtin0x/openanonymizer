//! `gen-stdnum-tables`: `crates/openanonymizer-stdnum/src/tables.rs` from python-stdnum 2.2 and Unicode 15.0.
//!
//! The tables are data the validators need verbatim: Python's `str.isspace` / `isdigit` / `isalpha` /
//! `isdecimal` ranges (`ucd.rs`), stdnum's character map, the IBAN BBAN layouts, the Belgian bank codes, the
//! Indonesian / Malaysian / Chinese region codes and the Dominican whitelists. They are read from python-stdnum's
//! source files at the release tag, each checked against its SHA-256: the `.dat` files with a port of
//! `stdnum.numdb`, and the character map (`stdnum/util.py`) and the whitelists (`stdnum/do/*.py`) as the literals
//! they are written as. No Python interpreter is involved. Re-run after upgrading python-stdnum (change `STDNUM`
//! and the hashes), then run `cargo test -p openanonymizer-stdnum`.
use crate::fetch;
use crate::ucd::{Class, Ucd, VERSION};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(crate) const DEFAULT_OUT: &str = "crates/openanonymizer-stdnum/src/tables.rs";

const STDNUM: &str = "2.2";
/// The files of python-stdnum read here, below `stdnum/` at the release tag, with their SHA-256.
const FILES: [(&str, &str); 8] = [
    ("util.py", "db256669d74825dda9a915ac210eb7a43e684dc056d5e110e4b694347df84306"),
    ("iban.dat", "26eb81bd1be33d376133277bc71723f2b720b4b2054875e52723149acab503e6"),
    ("be/banks.dat", "845256b02623b37dc05636194b68c2279b542c7c6df6d2774d37f90037d057bf"),
    ("id/loc.dat", "59815b1e9e6bde15f647f6eb5260c1f817badfa72832c8003195936bae6e6b73"),
    ("my/bp.dat", "ef73b4c0491f829a62cfebd3487b5887a070f3331ccec284fa3c71b56ecdb7e6"),
    ("cn/loc.dat", "2245716b825f9ce17ad50bc0fdc9176d7b8d356f927937afcf103efc1305fcf6"),
    ("do/rnc.py", "45a567d2e1a7000578ec54eb2ec6423ca4b67a22f3295736690ccd0d49478905"),
    ("do/cedula.py", "ea058daa4650f52b57d1aa72bb8fed004f4528c49370865822d5677029b6b60e"),
];

type Props = HashMap<String, String>;

/// One prefix range of a numdb file: its length, bounds, properties and children (indexes into `NumDb`).
struct Entry {
    length: usize,
    low: String,
    high: String,
    props: usize,
    children: usize,
}

/// A port of `stdnum.numdb.NumDB`: lists of entries, list 0 the top level. The ranges of one line share their
/// properties and their list of children, as in python-stdnum.
struct NumDb {
    lists: Vec<Vec<Entry>>,
    props: Vec<Props>,
}

impl NumDb {
    /// `numdb.read`.
    fn parse(text: &str) -> Result<NumDb, String> {
        let line_re =
            Regex::new(r"^(?P<indent> *)(?P<ranges>([^-,\s]+(-[^-,\s]+)?)(,[^-,\s]+(-[^-,\s]+)?)*)\s*(?P<props>.*)$")
                .expect("a valid pattern");
        let prop_re = Regex::new(r#"(?P<prop>[0-9a-zA-Z_-]+)="(?P<value>[^"]*)""#).expect("a valid pattern");
        let mut db = NumDb { lists: vec![Vec::new()], props: Vec::new() };
        let mut stack: HashMap<usize, usize> = HashMap::from([(0, 0)]);
        let mut last_indent = 0;
        for line in text.split_inclusive('\n') {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let m = line_re.captures(line.strip_suffix('\n').unwrap_or(line)).ok_or_else(|| format!("{line:?}"))?;
            let indent = m["indent"].len();
            let props: Props = prop_re.captures_iter(&m["props"]).map(|p| (p[1].to_owned(), p[2].to_owned())).collect();
            db.props.push(props);
            db.lists.push(Vec::new());
            let (props, children) = (db.props.len() - 1, db.lists.len() - 1);
            for range in m["ranges"].split(',') {
                let (low, high) = range.split_once('-').unwrap_or((range, range));
                if indent > last_indent {
                    // the children of the last entry at the previous level
                    let parent = db.lists[stack[&last_indent]].last().ok_or("an indented first line")?.children;
                    stack.insert(indent, parent);
                }
                let length = low.chars().count();
                let list = *stack.get(&indent).ok_or_else(|| format!("{line:?}: no parent at this indent"))?;
                db.lists[list].push(Entry { length, low: low.to_owned(), high: high.to_owned(), props, children });
                last_indent = indent;
            }
        }
        Ok(db)
    }

    /// `NumDB.info`: the parts of `number` with the properties of each (only the shortest match counts).
    fn info(&self, number: &str) -> Vec<(String, Props)> {
        let mut out = Vec::new();
        let mut number: Vec<char> = number.chars().collect();
        let mut prefixes: Vec<&Entry> = self.lists[0].iter().collect();
        while !number.is_empty() {
            let mut part_len = number.len();
            let mut properties = Props::new();
            let mut next: Vec<&Entry> = Vec::new();
            for e in &prefixes {
                if part_len < e.length {
                    continue;
                }
                let head: String = number[..e.length].iter().collect();
                if e.low.as_str() <= head.as_str() && head.as_str() <= e.high.as_str() {
                    if e.length < part_len {
                        part_len = e.length;
                        properties.clear();
                        next.clear();
                    }
                    properties.extend(self.props[e.props].iter().map(|(k, v)| (k.clone(), v.clone())));
                    next.extend(&self.lists[e.children]);
                }
            }
            out.push((number[..part_len].iter().collect(), properties));
            number.drain(..part_len);
            prefixes = next;
        }
        out
    }

    /// Whether the first part of `number` has properties (`info(number)[0][1]` is not empty).
    fn known(&self, number: &str) -> bool {
        self.info(number).first().is_some_and(|(_, props)| !props.is_empty())
    }
}

/// The source files, by name.
fn fetch_sources() -> Result<HashMap<&'static str, String>, String> {
    FILES
        .iter()
        .map(|&(name, sha256)| {
            let url = format!("https://raw.githubusercontent.com/arthurdejong/python-stdnum/{STDNUM}/stdnum/{name}");
            Ok((name, fetch::pinned(&url, sha256)?))
        })
        .collect()
}

/// The items of a Python dictionary literal of strings (the text between its braces), in order. Adjacent string
/// literals are joined, as Python does. Only what `util.py`'s character map uses: quoted strings without escapes,
/// comments.
fn python_dict_items(src: &str) -> Result<Vec<(String, String)>, String> {
    let mut items = Vec::new();
    let mut key: Option<String> = None;
    let mut literal: Option<String> = None;
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                let s = literal.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some(q) if q == c => break,
                        Some('\\') => return Err("an escape in a string literal".into()),
                        Some(ch) => s.push(ch),
                        None => return Err("an unterminated string literal".into()),
                    }
                }
            }
            '#' => {
                chars.by_ref().find(|&ch| ch == '\n');
            }
            ':' if key.is_none() => key = Some(literal.take().ok_or("a key that is not a string")?),
            ',' => {
                let value = literal.take().ok_or("a value that is not a string")?;
                items.push((key.take().ok_or("a value without a key")?, value));
            }
            c if c.is_whitespace() => {}
            c => return Err(format!("unexpected {c:?}")),
        }
    }
    if let Some(value) = literal {
        items.push((key.ok_or("a value without a key")?, value));
    }
    Ok(items)
}

/// `stdnum.util._char_map`: the dictionary of comma-separated character names to replacements, as a map of
/// characters (a character named twice keeps its last replacement).
fn char_map(util_py: &str, ucd: &Ucd) -> Result<BTreeMap<char, char>, String> {
    const START: &str = "_char_map = dict(_mk_char_map({";
    let start = util_py.find(START).ok_or("util.py: no _char_map")? + START.len();
    let end = start + util_py[start..].find("}))").ok_or("util.py: _char_map does not end")?;
    let items = python_dict_items(&util_py[start..end]).map_err(|e| format!("util.py _char_map: {e}"))?;
    let mut map = BTreeMap::new();
    for (names, value) in items {
        let mut value_chars = value.chars();
        let (Some(to), None) = (value_chars.next(), value_chars.next()) else {
            return Err(format!("util.py _char_map: the replacement {value:?} is not one character"));
        };
        for name in names.split(',') {
            map.insert(ucd.lookup(name)?, to);
        }
    }
    Ok(map)
}

/// The members of `whitelist = set('''...'''.split())` in a module's source, sorted.
fn whitelist(src: &str, file: &str) -> Result<BTreeSet<String>, String> {
    const START: &str = "whitelist = set('''";
    let start = src.find(START).ok_or_else(|| format!("{file}: no whitelist"))? + START.len();
    let end = start + src[start..].find("'''.split())").ok_or_else(|| format!("{file}: the whitelist does not end"))?;
    Ok(src[start..end].split_whitespace().map(str::to_owned).collect())
}

/// A BBAN structure: (count, class) parts, class n, a or c.
type Bban = Vec<(usize, char)>;

/// The IBAN registry: country code -> BBAN structure as (count, class), class n, a or c.
fn iban_bban(db: &NumDb) -> Result<Vec<(String, Bban)>, String> {
    let part_re = Regex::new(r"([1-9][0-9]*)!([nac])").expect("a valid pattern");
    let mut items = Vec::new();
    for a in 'A'..='Z' {
        for b in 'A'..='Z' {
            let cc = format!("{a}{b}");
            let info = db.info(&format!("{cc}00"));
            let props = &info[0].1;
            if props.is_empty() {
                continue;
            }
            let bban = props.get("bban").map_or("", String::as_str);
            if !part_re.replace_all(bban, "").is_empty() {
                return Err(format!("iban.dat {cc}: bban {bban:?}"));
            }
            let parts = part_re
                .captures_iter(bban)
                .map(|c| Ok((c[1].parse().map_err(|e| format!("iban.dat {cc}: {e}"))?, c[2].chars().next().unwrap())))
                .collect::<Result<_, String>>()?;
            items.push((cc, parts));
        }
    }
    Ok(items)
}

/// A county rule of `cn.ric.get_birth_place`: (kind, lo, hi), kind 0 = every year, 1 = lo <= year <= hi.
type Rule = (u8, i64, i64);

/// cn/loc: for each 6-digit code the county rules of `cn.ric.get_birth_place`, in order. A code without rules
/// is invalid, as is one whose properties have no county (`get_birth_place` raises), so neither is listed.
fn cn_loc(db: &NumDb) -> Vec<(u32, Vec<Rule>)> {
    let mut rows = Vec::new();
    for code in 0..1_000_000u32 {
        let info: Props = db.info(&format!("{code:06}")).into_iter().flat_map(|(_, props)| props).collect();
        let Some(counties) = info.get("county") else { continue };
        let mut rules = Vec::new();
        for county in counties.split(',') {
            let Some(rest) = county.strip_prefix('[') else {
                rules.push((0, 0, 0));
                break;
            };
            // `[start-end]name`; anything else raises, which ends the rules as running out of them does
            let Some((start, end)) = rest
                .split_once(']')
                .filter(|(_, c)| !c.contains(']'))
                .map(|(span, _)| span)
                .and_then(|span| span.split_once('-').filter(|(_, e)| !e.contains('-')))
            else {
                break;
            };
            let bound = |s: &str, open: i64| if s.is_empty() { Some(open) } else { s.trim().parse().ok() };
            let (Some(lo), Some(hi)) = (bound(start, -1_000_000_000), bound(end, 1_000_000_000)) else { break };
            rules.push((1, lo, hi));
        }
        if !rules.is_empty() {
            rows.push((code, rules));
        }
    }
    rows
}

fn render(ucd: &Ucd, src: &HashMap<&str, String>) -> Result<String, String> {
    let db = |name: &str| NumDb::parse(&src[name]).map_err(|e| format!("{name}: {e}"));
    let mut out = Vec::new();
    let mut w = |line: String| out.push(line);
    w("// SPDX-License-Identifier: BUSL-1.1".into());
    w(format!(
        "// @generated by `cargo xtask gen-stdnum-tables` from python-stdnum {STDNUM} and Unicode {VERSION}. Do not edit."
    ));
    w("// Derived from python-stdnum's data files (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his"
        .into());
    w("// permission; modified 2026. See NOTICE in this crate.".into());

    for (name, class) in [
        ("SPACE", Class::Space),
        ("DIGIT", Class::Digit),
        ("ALPHABETIC", Class::Alphabetic),
        ("DECIMAL", Class::Decimal),
    ] {
        let ranges: Vec<String> = ucd.ranges(class).iter().map(|(a, b)| format!("(0x{a:X}, 0x{b:X})")).collect();
        w(format!("pub static {name}: &[(u32, u32)] = &["));
        w(format!("    {}", ranges.join(", ")));
        w("];".into());
    }

    let map: Vec<String> = char_map(&src["util.py"], ucd)?
        .iter()
        .map(|(a, b)| format!("('\\u{{{:X}}}', '\\u{{{:X}}}')", u32::from(*a), u32::from(*b)))
        .collect();
    w("pub static CHAR_MAP: &[(char, char)] = &[".into());
    w(format!("    {}", map.join(", ")));
    w("];".into());

    w("pub static IBAN_BBAN: &[(&str, &[(usize, u8)])] = &[".into());
    for (cc, parts) in iban_bban(&db("iban.dat")?)? {
        let parts: Vec<String> = parts.iter().map(|(n, k)| format!("({n}, b'{k}')")).collect();
        w(format!("    (\"{cc}\", &[{}]),", parts.join(", ")));
    }
    w("];".into());

    let codes = |name: &str, digits: usize| -> Result<String, String> {
        let db = db(name)?;
        let all = 10usize.pow(u32::try_from(digits).expect("a few digits"));
        let known: Vec<String> =
            (0..all).map(|i| format!("{i:0digits$}")).filter(|c| db.known(c)).map(|c| format!("\"{c}\"")).collect();
        Ok(known.join(", "))
    };
    w(format!("pub static BE_BANKS: &[&str] = &[{}];", codes("be/banks.dat", 3)?));
    w(format!("pub static ID_LOC: &[&str] = &[{}];", codes("id/loc.dat", 4)?));
    w(format!("pub static MY_BP: &[&str] = &[{}];", codes("my/bp.dat", 2)?));

    w("/// cn/loc: (6-digit code, county rules); a rule is (kind, lo, hi), kind 0 = every year, 1 = lo <= year <= hi."
        .into());
    w("pub type CnLocRow = (u32, &'static [(u8, i32, i32)]);".into());
    w("pub static CN_LOC: &[CnLocRow] = &[".into());
    for (code, rules) in cn_loc(&db("cn/loc.dat")?) {
        let rules: Vec<String> = rules.iter().map(|(k, lo, hi)| format!("({k}, {lo}, {hi})")).collect();
        w(format!("    ({code}, &[{}]),", rules.join(", ")));
    }
    w("];".into());

    for (name, file) in [("DO_RNC_WHITELIST", "do/rnc.py"), ("DO_CEDULA_WHITELIST", "do/cedula.py")] {
        let list: Vec<String> = whitelist(&src[file], file)?.iter().map(|c| format!("\"{c}\"")).collect();
        w(format!("pub static {name}: &[&str] = &[{}];", list.join(", ")));
    }
    let mut text = out.join("\n");
    text.push('\n');
    Ok(text)
}

pub(crate) fn generate(out: &str) -> Result<(), String> {
    let text = render(&Ucd::fetch()?, &fetch_sources()?)?;
    if out == "-" {
        print!("{text}");
        return Ok(());
    }
    std::fs::write(out, &text).map_err(|e| format!("{out}: {e}"))?;
    eprintln!("{} lines -> {out}", text.lines().count());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{python_dict_items, NumDb};

    #[test]
    fn numdb_takes_the_shortest_match_and_its_children() {
        let db = NumDb::parse("# comment\n1-3 a=\"x\"\n  5 b=\"y\"\n12 c=\"z\"\n4,6 d=\"w\"\n").unwrap();
        let info = db.info("15");
        assert_eq!(info.len(), 2);
        assert_eq!((info[0].0.as_str(), info[0].1.get("a").map(String::as_str)), ("1", Some("x")));
        assert_eq!(info[1].1.get("b").map(String::as_str), Some("y"));
        assert!(db.known("6") && !db.known("7"));
    }

    #[test]
    fn adjacent_literals_join() {
        let items = python_dict_items("'A,' 'B':  # c\n ',', \"'\": 'x',").unwrap();
        let want = [("A,B", ","), ("'", "x")].map(|(k, v)| (k.to_owned(), v.to_owned()));
        assert_eq!(items, want);
    }
}
