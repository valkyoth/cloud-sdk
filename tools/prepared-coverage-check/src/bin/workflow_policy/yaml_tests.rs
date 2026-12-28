use super::*;

fn preflight(source: &str) -> Result<(), String> {
    reject_expansion_and_complexity(source, Path::new("fixture.yml"))
}

#[test]
fn reject_explicit_tags_before_core_resolution() {
    for source in [
        "!!str name: test",
        "name: !!str test",
        "fetch-depth: !!int 0x0",
        "active: !!bool TRUE",
        "on: !!null ~",
        "permissions: !!map {contents: read}",
        "steps: !!seq []",
        "name: !custom test",
    ] {
        assert!(preflight(source).is_err_and(|e| e.contains("YAML tag")));
    }
    assert!(preflight("name: '!!str quoted'").is_ok());
}

#[test]
fn both_depth_budgets_are_inclusive() {
    for n in [MAX_YAML_DEPTH, MAX_YAML_DEPTH + 1] {
        let block = format!("{}x", "- ".repeat(n));
        let flow = format!("{}x{}", "[".repeat(n), "]".repeat(n));
        let indentless = format!("items:\n- {}x{}", "[".repeat(n - 2), "]".repeat(n - 2));
        for doc in [block, flow, indentless] {
            assert_eq!(preflight(&doc).is_ok(), n == MAX_YAML_DEPTH);
        }
    }
}

#[test]
fn duplicate_keys_and_raw_nuls_stay_forbidden() {
    for source in [
        "name: first\nname: second",
        "permissions: {contents: read, 'contents': read}",
    ] {
        assert!(Yaml::load_from_str(source).is_err());
    }
    assert!(preflight("name: invalid\0suffix").is_err());
}
