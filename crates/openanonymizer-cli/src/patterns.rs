//! `patterns`: which engine every rule compiles to (regex, regex+checks or backtrack), and its compile time;
//! `prefixes`: the literal prefix set of one rule.
use openanonymizer_core::matching::{match_prefixes, Rx, PREFIX_LEN};
use openanonymizer_core::rules;
use std::collections::BTreeMap;

/// The family of a rule name: its file, or its section for the layouts, the providers and the dispatch tables
/// (`registry.layout`, `cue_dispatch.new`).
fn family(name: &str) -> String {
    let head = name.split('[').next().unwrap_or(name);
    let parts: Vec<&str> = head.split('.').collect();
    match parts[0] {
        "cue_dispatch" => parts[..2.min(parts.len())].join("."),
        _ if name.contains('[') => head.to_owned(),
        file => file.to_owned(),
    }
}

/// Fails when any rule does not compile (see `rules::check_patterns`).
pub(crate) fn run() -> Result<(), String> {
    let mut by_family: BTreeMap<String, BTreeMap<&'static str, usize>> = BTreeMap::new();
    let all = rules::all_specs();
    for (name, spec) in &all {
        let t = std::time::Instant::now();
        match Rx::try_from_spec(spec) {
            Ok(r) => {
                *by_family.entry(family(name)).or_default().entry(r.engine()).or_insert(0) += 1;
                if r.engine() != "regex" {
                    println!("{:14} {:>7.1}ms {name}", r.engine(), t.elapsed().as_secs_f64() * 1e3);
                }
            }
            Err(_) => println!("{:14} {name} (reported below)", "ERROR"),
        }
    }
    for (f, counts) in &by_family {
        println!("{f}: {counts:?}");
    }
    let errors = rules::check_patterns();
    for e in &errors {
        println!("ERROR {e}");
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("{} patterns fail to compile", errors.len()))
    }
}

/// The literal prefixes (at most 8 bytes each) that every match of rule `name` starts with: the input of the
/// cue-dispatch prefix gate.
pub(crate) fn prefixes(name: &str) -> Result<(), String> {
    let all = rules::all_specs();
    let (_, spec) = all.iter().find(|(n, _)| n == name).ok_or_else(|| format!("no rule {name}"))?;
    match match_prefixes(spec, PREFIX_LEN) {
        Some(l) => {
            let shown: Vec<String> = l.iter().take(40).map(|b| String::from_utf8_lossy(b).into_owned()).collect();
            println!("{} prefixes: {shown:?}", l.len());
        }
        None => println!("no finite prefix set"),
    }
    Ok(())
}
