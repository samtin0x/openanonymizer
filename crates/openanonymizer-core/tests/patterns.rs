//! Every rule of the rule files must compile in every variant, including the lazily compiled ones that the smoke
//! texts may never reach (a broken entry would otherwise panic on the first input that hits it).
use openanonymizer_core::rules;

#[test]
fn every_rule_compiles() {
    let all = rules::all_specs();
    assert!(all.len() > 1000, "only {} rules found", all.len());
    let errors = rules::check_patterns();
    assert!(
        errors.is_empty(),
        "{} rules fail:\n{}",
        errors.len(),
        errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    );
}
