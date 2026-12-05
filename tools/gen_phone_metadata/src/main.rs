//! Generates the numbering-plan tables of `openanonymizer-core` (`src/detectors/phone/plan/data.rs`) from
//! libphonenumber's `resources/PhoneNumberMetadata.xml`.
//!
//! The tables keep what parsing, the possible-length check, validation and the number type read: per territory
//! the country calling code, the international and national prefixes, the national prefix for parsing and its
//! transform rule, the leading digits of a region that shares its calling code, and the national-number patterns
//! and possible lengths of the general description and of each number type. Formatting rules are left out.
//!
//! Derived fields follow libphonenumber's metadata build (`BuildMetadataFromXml`): the national prefix for parsing
//! defaults to the national prefix; the general description's possible lengths are the union of those of the
//! number types (`noInternationalDialling` excluded), and its local-only lengths those of the types that are not
//! also national lengths; whitespace is removed from patterns; the regions of a calling code list the main region
//! first, then the others in file order.
//!
//! Usage (`tools/gen_phone_metadata.sh` downloads the pinned release and runs this):
//!
//! ```text
//! gen-phone-metadata METADATA_XML VERSION OUT_RS
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::process::ExitCode;

/// The number types, in the order of `NumberType` in the core crate (their XML element names).
const TYPES: [&str; 10] = [
    "fixedLine",
    "mobile",
    "tollFree",
    "premiumRate",
    "sharedCost",
    "personalNumber",
    "voip",
    "pager",
    "uan",
    "voicemail",
];

/// The region code of the non-geographical entities (UN M.49 "world").
const NON_GEO: &str = "001";

/// A number description: its national-number pattern and possible lengths.
#[derive(Debug, Clone)]
struct Desc {
    pattern: String,
    lengths: Vec<u8>,
    local_only: Vec<u8>,
}

/// The numbering plan of one territory.
#[derive(Debug)]
struct Plan {
    id: String,
    country_code: u16,
    international_prefix: Option<String>,
    national_prefix: Option<String>,
    national_prefix_for_parsing: Option<String>,
    national_prefix_transform_rule: Option<String>,
    leading_digits: Option<String>,
    main_country_for_code: bool,
    general: Desc,
    types: Vec<Option<Desc>>,
}

impl Plan {
    /// libphonenumber's `sameMobileAndFixedLinePattern`: both absent, or both with the same pattern.
    fn same_mobile_and_fixed_line(&self) -> bool {
        match (&self.types[0], &self.types[1]) {
            (None, None) => true,
            (Some(f), Some(m)) => f.pattern == m.pattern,
            _ => false,
        }
    }
}

fn strip_whitespace(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// An attribute holding a pattern or prefix, without whitespace; absent or empty is `None`.
fn attr(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    node.attribute(name).map(strip_whitespace).filter(|s| !s.is_empty())
}

fn child<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    node.children().find(|c| c.has_tag_name(name))
}

/// A list of possible lengths: comma-separated numbers and ranges ("8,9", "[7-9]", "6,[8-10]").
fn parse_lengths(s: &str) -> Result<Vec<u8>, String> {
    let mut out = BTreeSet::new();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(range) = part.strip_prefix('[').and_then(|p| p.strip_suffix(']')) {
            let (lo, hi) = range.split_once('-').ok_or_else(|| format!("bad length range {part:?}"))?;
            let (lo, hi): (u8, u8) =
                (lo.parse().map_err(|e| format!("{part:?}: {e}"))?, hi.parse().map_err(|e| format!("{part:?}: {e}"))?);
            if lo >= hi {
                return Err(format!("empty length range {part:?}"));
            }
            out.extend(lo..=hi);
        } else {
            out.insert(part.parse().map_err(|e| format!("bad length {part:?}: {e}"))?);
        }
    }
    Ok(out.into_iter().collect())
}

/// A number type's description, or `None` when the territory has no element for it.
fn type_desc(territory: roxmltree::Node<'_, '_>, tag: &str) -> Result<Option<Desc>, String> {
    let Some(node) = child(territory, tag) else { return Ok(None) };
    let pattern = child(node, "nationalNumberPattern")
        .and_then(|p| p.text())
        .map(strip_whitespace)
        .ok_or_else(|| format!("{tag} without nationalNumberPattern"))?;
    let lengths = child(node, "possibleLengths").ok_or_else(|| format!("{tag} without possibleLengths"))?;
    Ok(Some(Desc {
        pattern,
        lengths: parse_lengths(lengths.attribute("national").unwrap_or(""))?,
        local_only: parse_lengths(lengths.attribute("localOnly").unwrap_or(""))?,
    }))
}

fn parse_territory(t: roxmltree::Node<'_, '_>) -> Result<Plan, String> {
    let id = t.attribute("id").ok_or("territory without id")?.to_string();
    let ctx = |e: String| format!("{id}: {e}");
    let country_code = t
        .attribute("countryCode")
        .ok_or_else(|| ctx("no countryCode".into()))?
        .parse()
        .map_err(|e| ctx(format!("countryCode: {e}")))?;
    let types: Vec<Option<Desc>> = TYPES.iter().map(|tag| type_desc(t, tag)).collect::<Result<_, _>>().map_err(ctx)?;
    let mut lengths = BTreeSet::new();
    let mut local = BTreeSet::new();
    for d in types.iter().flatten() {
        lengths.extend(&d.lengths);
        local.extend(&d.local_only);
    }
    let general_pattern = child(t, "generalDesc")
        .and_then(|g| child(g, "nationalNumberPattern"))
        .and_then(|p| p.text())
        .map(strip_whitespace)
        .ok_or_else(|| ctx("no generalDesc pattern".into()))?;
    let general = Desc {
        pattern: general_pattern,
        local_only: local.difference(&lengths).copied().collect(),
        lengths: lengths.into_iter().collect(),
    };
    let national_prefix = attr(t, "nationalPrefix");
    Ok(Plan {
        national_prefix_for_parsing: attr(t, "nationalPrefixForParsing").or_else(|| national_prefix.clone()),
        national_prefix,
        international_prefix: attr(t, "internationalPrefix"),
        national_prefix_transform_rule: attr(t, "nationalPrefixTransformRule"),
        leading_digits: attr(t, "leadingDigits"),
        main_country_for_code: t.attribute("mainCountryForCode") == Some("true"),
        id,
        country_code,
        general,
        types,
    })
}

fn parse(xml: &str) -> Result<Vec<Plan>, String> {
    // the file starts with its DTD (element declarations only, no entities)
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml, opts).map_err(|e| e.to_string())?;
    let territories = doc
        .descendants()
        .find(|n| n.has_tag_name("territories"))
        .ok_or("no <territories> element")?
        .children()
        .filter(|n| n.has_tag_name("territory"));
    territories.map(parse_territory).collect()
}

/// Calling code -> its regions: the main region first, then the others in file order (non-geographical
/// entities are "001").
fn country_codes(plans: &[Plan]) -> BTreeMap<u16, Vec<String>> {
    let mut out: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for p in plans {
        let regions = out.entry(p.country_code).or_default();
        if p.main_country_for_code {
            regions.insert(0, p.id.clone());
        } else {
            regions.push(p.id.clone());
        }
    }
    out
}

/// Interns pattern strings: one table entry per distinct pattern.
#[derive(Default)]
struct Patterns {
    list: Vec<String>,
    index: BTreeMap<String, usize>,
}

impl Patterns {
    fn id(&mut self, p: &str) -> usize {
        if let Some(&i) = self.index.get(p) {
            return i;
        }
        self.list.push(p.to_string());
        self.index.insert(p.to_string(), self.list.len() - 1);
        self.list.len() - 1
    }
}

fn str_lit(s: &str) -> String {
    format!("{s:?}")
}

fn opt_lit(s: Option<&str>) -> String {
    s.map_or_else(|| "None".into(), |v| format!("Some({})", str_lit(v)))
}

fn opt_id(p: &mut Patterns, s: Option<&str>) -> String {
    s.map_or_else(|| "None".into(), |v| format!("Some({})", p.id(v)))
}

fn lens(v: &[u8]) -> String {
    let items: Vec<String> = v.iter().map(u8::to_string).collect();
    format!("&[{}]", items.join(", "))
}

fn desc_lit(full: &mut Patterns, d: &Desc) -> String {
    format!(
        "Desc {{ pattern: {}, lengths: {}, local_only: {} }}",
        full.id(&d.pattern),
        lens(&d.lengths),
        lens(&d.local_only)
    )
}

fn plan_lit(full: &mut Patterns, prefix: &mut Patterns, p: &Plan) -> String {
    let types: Vec<String> = p
        .types
        .iter()
        .map(|t| t.as_ref().map_or_else(|| "None".into(), |d| format!("Some({})", desc_lit(full, d))))
        .collect();
    format!(
        "Plan {{ id: {}, country_code: {}, international_prefix: {}, national_prefix: {}, \
         national_prefix_for_parsing: {}, national_prefix_transform_rule: {}, leading_digits: {}, \
         same_mobile_and_fixed_line: {}, general: {}, types: [{}] }},",
        str_lit(&p.id),
        p.country_code,
        opt_id(prefix, p.international_prefix.as_deref()),
        opt_lit(p.national_prefix.as_deref()),
        opt_id(prefix, p.national_prefix_for_parsing.as_deref()),
        opt_lit(p.national_prefix_transform_rule.as_deref()),
        opt_id(prefix, p.leading_digits.as_deref()),
        p.same_mobile_and_fixed_line(),
        desc_lit(full, &p.general),
        types.join(", ")
    )
}

fn rust_source(plans: &[Plan], version: &str) -> String {
    let mut full = Patterns::default();
    let mut prefix = Patterns::default();
    let mut geo: Vec<&Plan> = plans.iter().filter(|p| p.id != NON_GEO).collect();
    geo.sort_by(|a, b| a.id.cmp(&b.id));
    let mut non_geo: Vec<&Plan> = plans.iter().filter(|p| p.id == NON_GEO).collect();
    non_geo.sort_by_key(|p| p.country_code);
    let geo_lits: Vec<String> = geo.iter().map(|p| plan_lit(&mut full, &mut prefix, p)).collect();
    let non_geo_lits: Vec<String> = non_geo.iter().map(|p| plan_lit(&mut full, &mut prefix, p)).collect();
    let codes = country_codes(plans);

    let mut s = String::new();
    let _ = writeln!(
        s,
        "// @generated by tools/gen_phone_metadata from libphonenumber {version} (resources/PhoneNumberMetadata.xml). \
         Do not edit."
    );
    s.push_str(
        "// Copyright (C) 2009 The Libphonenumber Authors. Licensed under the Apache License, Version 2.0; see \
         THIRD_PARTY_NOTICES.\n\n",
    );
    s.push_str("use super::metadata::{Desc, Plan};\n\n");
    s.push_str("/// The libphonenumber release the tables are generated from.\n");
    let _ = writeln!(s, "pub(super) const VERSION: &str = {};\n", str_lit(version));
    s.push_str("/// The national-number patterns of the descriptions (matched in full), by index.\n");
    let _ = writeln!(s, "pub(super) static NUMBER_PATTERNS: [&str; {}] = [", full.list.len());
    for p in &full.list {
        let _ = writeln!(s, "    {},", str_lit(p));
    }
    s.push_str("];\n\n");
    s.push_str(
        "/// The prefix patterns (international prefixes, national prefixes for parsing, leading digits; matched at\n\
         /// the start), by index.\n",
    );
    let _ = writeln!(s, "pub(super) static PREFIX_PATTERNS: [&str; {}] = [", prefix.list.len());
    for p in &prefix.list {
        let _ = writeln!(s, "    {},", str_lit(p));
    }
    s.push_str("];\n\n");
    s.push_str("/// The plans of the regions, sorted by region code.\n");
    let _ = writeln!(s, "pub(super) static REGIONS: [Plan; {}] = [", geo_lits.len());
    for l in &geo_lits {
        let _ = writeln!(s, "    {l}");
    }
    s.push_str("];\n\n");
    s.push_str("/// The plans of the non-geographical entities (region \"001\"), sorted by calling code.\n");
    let _ = writeln!(s, "pub(super) static NON_GEO: [Plan; {}] = [", non_geo_lits.len());
    for l in &non_geo_lits {
        let _ = writeln!(s, "    {l}");
    }
    s.push_str("];\n\n");
    s.push_str("/// Calling code -> its regions (the main region first), sorted by calling code.\n");
    let _ = writeln!(s, "pub(super) static COUNTRY_CODES: [(u16, &[&str]); {}] = [", codes.len());
    for (cc, regions) in &codes {
        let rs: Vec<String> = regions.iter().map(|r| str_lit(r)).collect();
        let _ = writeln!(s, "    ({cc}, &[{}]),", rs.join(", "));
    }
    s.push_str("];\n");
    s
}

fn run(args: &[String]) -> Result<(), String> {
    let [xml_path, version, out] = args else {
        return Err("usage: gen-phone-metadata METADATA_XML VERSION OUT_RS".into());
    };
    let xml = std::fs::read_to_string(xml_path).map_err(|e| format!("{xml_path}: {e}"))?;
    let plans = parse(&xml)?;
    std::fs::write(out, rust_source(&plans, version)).map_err(|e| format!("{out}: {e}"))?;
    eprintln!("{} plans from {xml_path}", plans.len());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
