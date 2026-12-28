//! No two rules of `src/emit/by_hash/code.rs` write the same bytes of one program. The rules of a
//! program are applied in table order, so where two meet the later one leaves half of the earlier:
//! a branch written over the literal of a multiply is a multiply by that branch's bits.
//!
//! Read from the table's text: `CODE` is the crate's own, and a test in `emit/by_hash.rs` would
//! change the key of every kept translation.

use std::collections::BTreeMap;

/// The number after `name:` in `rule`.
fn field(rule: &str, name: &str) -> Option<u64> {
    let text = rule.split_once(&format!("{name}:"))?.1.split([',', '}']).next()?.trim().replace('_', "");
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

type Rules = BTreeMap<(u64, u64), Vec<(u64, u64)>>;

/// The stretches (`from..to`) of each program (length, FNV) in a table's text.
fn rules(table: &str) -> Rules {
    let text: String = table.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let mut out = Rules::new();
    for rule in text.split("Code {").skip(1) {
        let get = |name| field(rule, name).unwrap_or_else(|| panic!("no number for `{name}` in the rule: {rule}"));
        out.entry((get("len"), get("fnv"))).or_default().push((get("from"), get("to")));
    }
    out
}

/// The pairs of stretches of one program that share bytes.
fn overlaps(rules: &Rules) -> Vec<String> {
    let mut out = Vec::new();
    for ((_, fnv), stretches) in rules {
        let mut sorted = stretches.clone();
        sorted.sort_unstable();
        for pair in sorted.windows(2) {
            if pair[1].0 < pair[0].1 {
                out.push(format!("{fnv:#018x}: {:#x?} and {:#x?}", pair[0], pair[1]));
            }
        }
    }
    out
}

#[test]
fn no_two_rules_write_the_same_bytes_of_a_program() {
    let table = include_str!("../src/emit/by_hash/code.rs");
    let rules = rules(table);
    assert!(rules.values().map(Vec::len).sum::<usize>() > 100, "the table's text was not read");
    let found = overlaps(&rules);
    assert!(found.is_empty(), "rules that write over each other:\n{}", found.join("\n"));
}

#[test]
fn an_overlap_is_found_and_touching_rules_are_not() {
    let table = "Code { len: 8, fnv: 0xa_b, from: 0x0, to: 0x8, words: &[] },\n\
                 Code { len: 8, fnv: 0xab, from: 0x4, to: 0x8, words: &[] },\n\
                 Code { len: 8, fnv: 0xcd, from: 0x0, to: 0x4, words: &[] },\n\
                 Code { len: 8, fnv: 0xcd, from: 0x4, to: 0x8, words: &[] },";
    let found = overlaps(&rules(table));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("0x00000000000000ab"), "{found:?}");
}

/// `trace_shadow_rays_full_res_has_unshifted_offsets` in `emit/by_hash.rs` counts two rules on
/// CS_TraceShadowRays_ScreenSpaceOnlyFullRes. The linear shadow atlas adds a third, so that count
/// fails; it stays as it is because a change there rebuilds every kept translation. What it guards
/// is checked here: each rule keeps its length and ends before 0x631c, so nothing after it moves.
#[test]
fn the_full_res_shadow_trace_keeps_its_offsets() {
    let table = include_str!("../src/emit/by_hash/code.rs");
    let stretches = &rules(table)[&(29632, 0x40c3_10aa_bce1_82f4)];
    assert_eq!(stretches, &[(0x60d8, 0x60f0), (0x6318, 0x631c), (0x60d0, 0x60d4)]);
    assert!(stretches.iter().all(|&(_, to)| to <= 0x631c));
}
