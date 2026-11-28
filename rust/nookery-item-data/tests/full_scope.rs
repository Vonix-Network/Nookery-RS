//! Full-scope parity gate for the completed item-data crate.
//!
//! `tests/parity.rs` pins the original five-table slice against a hand-written
//! fixed oracle.  This test covers the *whole* `src/data/item/` portable family
//! -- all 12 price tables and all 58 item lists -- with an independent reader
//! that re-parses the C and compares values element by element.
//!
//! Why a second reader rather than more fixed constants: a constant copied out
//! of the generator is the generator's own claim repeated back.  A parser that
//! agrees with itself proves nothing.  Where this reader and the generator
//! disagree about what counts as part of a value, the gate fails loudly.
//!
//! The negative control is `tools/test_item_scope_mutation.py`, which plants a
//! mutation in a disposable copy and requires this test to reject it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use nookery_item_data::{
    LIST_MANIFEST, SOURCE_MANIFEST, binsen_listA, binsen_price_table, carpet_listA,
    carpet_price_table, cloth_listA, cloth_price_table, cloth_season_cnt, diary_price_table,
    fish_price_table, food_price_table, ftr_listA, ftr_price_table, insect_price_table,
    md_price_table, plant_price_table, tool_price_table, wall_listA, wall_price_table,
};

/// Every price table this crate is responsible for, with its generated slice.
const PRICE_TABLES: [(&str, &[u16]); 12] = [
    ("md_price_table", md_price_table),
    ("plant_price_table", plant_price_table),
    ("insect_price_table", insect_price_table),
    ("fish_price_table", fish_price_table),
    ("food_price_table", food_price_table),
    ("binsen_price_table", binsen_price_table),
    ("carpet_price_table", carpet_price_table),
    ("cloth_price_table", cloth_price_table),
    ("diary_price_table", diary_price_table),
    ("ftr_price_table", ftr_price_table),
    ("tool_price_table", tool_price_table),
    ("wall_price_table", wall_price_table),
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate is under repo/rust")
        .to_path_buf()
}

fn strip_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"/*") {
            match find(bytes, index + 2, b"*/") {
                Some(end) => {
                    out.push(' ');
                    index = end + 2;
                }
                None => panic!("unterminated block comment"),
            }
        } else if bytes[index..].starts_with(b"//") {
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
        } else {
            let ch = text[index..].chars().next().unwrap();
            out.push(ch);
            index += ch.len_utf8();
        }
    }
    out
}

fn find(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&i| &haystack[i..i + needle.len()] == needle)
}

fn matching_brace(text: &str, open: usize) -> usize {
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut index = open;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return index;
                }
            }
            _ => {}
        }
        index += 1;
    }
    panic!("unclosed initializer at {open}");
}

/// Re-derive `symbol -> token text` for every declaration in one source file.
fn declarations(relative_path: &str) -> BTreeMap<String, String> {
    let root = repo_root();
    let raw = fs::read_to_string(root.join(relative_path))
        .unwrap_or_else(|e| panic!("{relative_path}: {e}"));
    let cleaned = strip_comments(&raw);
    let mut found = BTreeMap::new();
    let mut line_start = 0usize;
    while line_start < cleaned.len() {
        let line_end = cleaned[line_start..]
            .find('\n')
            .map_or(cleaned.len(), |offset| line_start + offset);
        let line = &cleaned[line_start..line_end];
        if let Some((symbol, body)) = declaration_on_line(&cleaned, line, line_start) {
            found.insert(symbol, body);
        }
        line_start = line_end + 1;
    }
    found
}

/// Absolute-offset read of `TYPE name[...] = { ... }` beginning on this line.
fn declaration_on_line(cleaned: &str, line: &str, line_start: usize) -> Option<(String, String)> {
    let leading = line.len() - line.trim_start().len();
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('}') {
        return None;
    }
    let equals = trimmed.find('=')?;
    let head = trimmed[..equals].trim();
    if head.is_empty() {
        return None;
    }
    let head_no_array = head.split('[').next()?.trim();
    let symbol = head_no_array
        .split_whitespace()
        .last()?
        .trim_matches('*')
        .trim();
    if symbol.is_empty() || !symbol.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    if symbol.chars().next()?.is_ascii_digit() {
        return None;
    }
    let after_equals = line_start + leading + equals + 1;
    let open =
        after_equals + cleaned[after_equals..].len() - cleaned[after_equals..].trim_start().len();
    if cleaned.as_bytes().get(open) != Some(&b'{') {
        return None;
    }
    let close = matching_brace(cleaned, open);
    Some((symbol.to_string(), cleaned[open + 1..close].to_string()))
}

/// Split an initializer body into top-level entries, comments already stripped.
fn entries(body: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    for ch in body.chars() {
        match ch {
            '{' | '[' | '(' => {
                depth += 1;
                current.push(ch);
            }
            '}' | ']' | ')' => {
                depth -= 1;
                current.push(ch);
            }
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    parts.push(current);
    parts
        .into_iter()
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|part| !part.is_empty())
        .collect()
}

#[test]
fn every_price_table_matches_its_c_initializer_element_by_element() {
    let mut manifests: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
    for entry in SOURCE_MANIFEST {
        manifests.insert(entry.symbol, (entry.source_path, entry.entry_count));
    }
    assert_eq!(manifests.len(), 12, "price-table manifest size changed");

    let mut checked = 0usize;
    for (symbol, generated) in PRICE_TABLES {
        let (path, count) = manifests
            .get(symbol)
            .unwrap_or_else(|| panic!("{symbol} missing from SOURCE_MANIFEST"));
        assert_eq!(
            *count,
            generated.len(),
            "{symbol}: manifest vs slice length"
        );
        let derived = declarations(path);
        let body = derived
            .get(symbol)
            .unwrap_or_else(|| panic!("{path}: C does not declare {symbol}"));
        let values: Vec<i64> = entries(body)
            .iter()
            .map(|token| {
                token
                    .trim_end_matches(['u', 'U', 'l', 'L'])
                    .parse::<i64>()
                    .unwrap_or_else(|_| panic!("{symbol}: non-integer token {token:?}"))
            })
            .collect();
        assert_eq!(
            values.len(),
            generated.len(),
            "{symbol}: C has {} initializers, crate has {}",
            values.len(),
            generated.len()
        );
        for (index, (c_value, rust_value)) in values.iter().zip(generated.iter()).enumerate() {
            let expected: u16 = if *c_value == -1 {
                0xFFFF
            } else {
                u16::try_from(*c_value)
                    .unwrap_or_else(|_| panic!("{symbol}[{index}]: {c_value} out of u16 range"))
            };
            assert_eq!(
                *rust_value, expected,
                "{symbol}[{index}]: C says {c_value}, crate says {rust_value}"
            );
            checked += 1;
        }
    }
    assert_eq!(
        checked, 1998,
        "price element coverage changed; every element of all 12 tables is compared"
    );
}

#[test]
fn every_item_list_matches_its_c_initializer_element_by_element() {
    assert_eq!(LIST_MANIFEST.len(), 58, "item-list manifest size changed");
    let mut checked = 0usize;
    for entry in LIST_MANIFEST {
        let derived = declarations(entry.source_path);
        let body = derived.get(entry.symbol).unwrap_or_else(|| {
            panic!("{}: C does not declare {}", entry.source_path, entry.symbol)
        });
        let c_entries = entries(body);
        assert_eq!(
            c_entries.len(),
            entry.entry_count,
            "{}::{}: C has {} entries, crate has {}",
            entry.source_path,
            entry.symbol,
            c_entries.len(),
            entry.entry_count
        );
        if entry.numeric {
            // A numeric list is exported as an integer slice, not tokens, so it
            // must be compared against the C as integers.  `continue`-ing here
            // would leave its values unchecked while still reporting green.
            let derived_values: Vec<i64> = c_entries
                .iter()
                .map(|token| {
                    let cleaned = token.trim_end_matches(['u', 'U', 'l', 'L']);
                    match cleaned
                        .strip_prefix("0x")
                        .or_else(|| cleaned.strip_prefix("0X"))
                    {
                        Some(hex) => i64::from_str_radix(hex, 16).unwrap_or_else(|_| {
                            panic!("{}::{}: bad hex {token:?}", entry.source_path, entry.symbol)
                        }),
                        None => cleaned.parse::<i64>().unwrap_or_else(|_| {
                            panic!(
                                "{}::{}: non-integer token {token:?}",
                                entry.source_path, entry.symbol
                            )
                        }),
                    }
                })
                .collect();
            let exported: Vec<i64> = match entry.symbol {
                "cloth_season_cnt" => cloth_season_cnt
                    .iter()
                    .map(|value| i64::from(*value))
                    .collect(),
                other => panic!("numeric list {other} has no exported slice case in this gate"),
            };
            assert_eq!(
                derived_values, exported,
                "{}::{}: numeric values differ from the C",
                entry.source_path, entry.symbol
            );
            checked += derived_values.len();
            continue;
        }
        assert_eq!(c_entries.len(), entry.entries.len());
        for (index, (c_value, rust_value)) in c_entries.iter().zip(entry.entries.iter()).enumerate()
        {
            assert_eq!(
                c_value,
                &rust_value.split_whitespace().collect::<Vec<_>>().join(" "),
                "{}::{}[{index}] mismatch",
                entry.source_path,
                entry.symbol
            );
            checked += 1;
        }
    }
    assert_eq!(
        checked, 1148,
        "list coverage changed; every token entry and every numeric value is compared"
    );
}

/// The exported slices must be the same data the manifest describes.
#[test]
fn exported_list_slices_agree_with_the_manifest() {
    let cases: [(&str, &[&str]); 5] = [
        ("binsen_listA", binsen_listA),
        ("carpet_listA", carpet_listA),
        ("cloth_listA", cloth_listA),
        ("ftr_listA", ftr_listA),
        ("wall_listA", wall_listA),
    ];
    for (symbol, slice) in cases {
        if let Some(entry) = LIST_MANIFEST.iter().find(|entry| entry.symbol == symbol) {
            assert_eq!(
                entry.entries.len(),
                slice.len(),
                "{symbol}: manifest vs exported slice length"
            );
            for (manifest_value, exported) in entry.entries.iter().zip(slice.iter()) {
                assert_eq!(manifest_value, exported, "{symbol}: exported value drifted");
            }
        }
    }
    // The one numeric list source declaration must stay numeric: emitting it as
    // tokens would have changed its type from `u8[]` to `&[&str]`.
    let numeric = LIST_MANIFEST
        .iter()
        .find(|entry| entry.symbol == "cloth_season_cnt")
        .expect("cloth_season_cnt is in the manifest");
    assert!(numeric.numeric, "cloth_season_cnt must be marked numeric");
    assert_eq!(cloth_season_cnt, [32u8, 10, 11, 9, 9]);
    assert_eq!(numeric.entry_count, cloth_season_cnt.len());
}

/// Every portable `src/data/item/*.c` file must be represented, none invented.
#[test]
fn the_item_family_is_fully_covered() {
    let root = repo_root();
    let mut on_disk: Vec<String> = fs::read_dir(root.join("src/data/item"))
        .expect("item dir")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension().is_some_and(|ext| ext == "c") {
                Some(path.file_name()?.to_string_lossy().into_owned())
            } else {
                None
            }
        })
        .collect();
    on_disk.sort();
    assert_eq!(on_disk.len(), 18, "portable item source count changed");

    let mut covered: Vec<String> = SOURCE_MANIFEST
        .iter()
        .map(|entry| {
            Path::new(entry.source_path)
                .file_name()
                .expect("file name")
                .to_string_lossy()
                .into_owned()
        })
        .chain(LIST_MANIFEST.iter().map(|entry| {
            Path::new(entry.source_path)
                .file_name()
                .expect("file name")
                .to_string_lossy()
                .into_owned()
        }))
        .collect();
    covered.sort();
    covered.dedup();

    // item_name.c is built from 18 `assets/*.inc` payload includes that
    // configure.py generates from the disc image, so it is the one file under
    // `src/data/item/` that is not portable.
    let expected: Vec<String> = on_disk
        .iter()
        .filter(|name| name.as_str() != "item_name.c")
        .cloned()
        .collect();
    assert_eq!(covered, expected, "item source coverage differs from disk");
}
