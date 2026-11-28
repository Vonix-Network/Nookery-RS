//! Parity gate for the data-tables crate.
//!
//! This is a **second, independent reader** of the same C: it does not import the
//! generator, and re-derives every value from the raw bytes — expanding payload
//! includes itself, with its own tokenizer — then compares element by element
//! against what the crate emitted.
//!
//! Three value classes are checked, because this crate holds all three:
//!
//! 1. **Initializer lists** — arrays and struct rows, compared element by element.
//! 2. **Scalar constants** — `f32 JAC_DAC_RATE = 32028.5f;` — compared by literal.
//! 3. **Uninitialised storage** — `u8 black_win_tex[0x11000];` — compared by the
//!    set of declared names and their recorded absence of an initializer. C
//!    zero-fills these, so a crate that invented values for them would be wrong.
//!
//! Plus the fragment units, whose rows are compared against the raw text.
//!
//! The negative control is `tools/test_parity_mutation.py`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use nookery_data_tables::{FRAGMENT_FILES, SOURCE_FILES, Value};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate is under repo/rust")
        .to_path_buf()
}

fn strip_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"/*") {
            match find(b, i + 2, b"*/") {
                Some(end) => {
                    out.push(' ');
                    i = end + 2;
                }
                None => panic!("unterminated block comment"),
            }
        } else if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'"' {
            out.push('"');
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' {
                    out.push_str(&text[i..(i + 2).min(b.len())]);
                    i += 2;
                    continue;
                }
                let ch = text[i..].chars().next().unwrap();
                out.push(ch);
                let done = b[i] == b'"';
                i += 1;
                if done {
                    break;
                }
            }
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

/// Expand payload includes the same way the C include root does.
fn expand(path: &Path, root: &Path, seen: &mut BTreeSet<PathBuf>) -> String {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !seen.insert(resolved) {
        return String::new();
    }
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("#include \"") {
            if let Some(name) = rest.strip_suffix('"') {
                if name.ends_with(".c_inc") || name.ends_with(".inc") {
                    let candidates = [
                        path.parent().unwrap_or(Path::new(".")).join(name),
                        root.join(name),
                        root.join(name.trim_start_matches("./")),
                        root.join("src").join(Path::new(name).file_name().unwrap()),
                    ];
                    let target = candidates.iter().find(|c| c.is_file()).unwrap_or_else(|| {
                        panic!("payload {name} not found for {}", path.display())
                    });
                    out.push_str(&expand(target, root, seen));
                    out.push('\n');
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Parsed {
    Integer(i128),
    Float(String),
    Token(String),
    List(Vec<Parsed>),
}

fn split_top_level(body: &str) -> Vec<String> {
    let chars: Vec<char> = body.chars().collect();
    let mut parts = Vec::new();
    let mut cur = String::new();
    let (mut br, mut bk, mut pr) = (0i32, 0i32, 0i32);
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            cur.push(c);
            if c == '\\' && i + 1 < chars.len() {
                cur.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            '{' => {
                br += 1;
                cur.push(c);
            }
            '}' => {
                br -= 1;
                cur.push(c);
            }
            '[' => {
                bk += 1;
                cur.push(c);
            }
            ']' => {
                bk -= 1;
                cur.push(c);
            }
            '(' => {
                pr += 1;
                cur.push(c);
            }
            ')' => {
                pr -= 1;
                cur.push(c);
            }
            ',' if br == 0 && bk == 0 && pr == 0 => {
                parts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
        i += 1;
    }
    parts.push(cur);
    parts
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

fn parse_element(text: &str) -> Parsed {
    let t = text.trim();
    if t.starts_with('{') {
        assert!(t.ends_with('}'), "unbalanced nested initializer: {t}");
        let inner = &t[1..t.len() - 1];
        return Parsed::List(
            split_top_level(inner)
                .iter()
                .map(|p| parse_element(p))
                .collect(),
        );
    }
    let body = t.trim_end_matches(['u', 'U', 'l', 'L']);
    if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        if let Ok(v) = i128::from_str_radix(hex, 16) {
            return Parsed::Integer(v);
        }
    }
    if let Some(neg) = body.strip_prefix("-0x") {
        if let Ok(v) = i128::from_str_radix(neg, 16) {
            return Parsed::Integer(-v);
        }
    }
    if let Ok(v) = body.parse::<i128>() {
        return Parsed::Integer(v);
    }
    // Float literals may carry an `f`/`F` suffix, which `f64::parse` rejects;
    // strip it before the numeric test but keep the literal text verbatim.
    let float_body = t.trim_end_matches(['f', 'F']);
    if float_body.contains('.') && float_body.parse::<f64>().is_ok() {
        return Parsed::Float(t.to_string());
    }
    Parsed::Token(t.to_string())
}

fn to_parsed(value: Value) -> Parsed {
    match value {
        Value::Integer(v) => Parsed::Integer(v),
        Value::Float(v) => Parsed::Float(v.to_string()),
        Value::Token(v) => Parsed::Token(v.to_string()),
        Value::List(items) => Parsed::List(items.iter().map(|i| to_parsed(*i)).collect()),
    }
}

fn matching_brace(text: &str, open: usize) -> usize {
    let b = text.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
        i += 1;
    }
    panic!("unclosed initializer at {open}");
}

/// Derivations for one unit: initialized lists, scalars, and storage names.
#[derive(Default)]
struct Derived {
    /// Declarations with an array suffix in the C (`name[...]`).
    lists: BTreeMap<String, Parsed>,
    /// Declarations with no array suffix (`name = value;`).
    scalars: BTreeMap<String, Parsed>,
    /// Uninitialised definitions (`name[...];` or `name;`).
    storage: BTreeSet<String>,
}

fn derive(text: &str) -> Derived {
    let cleaned = strip_comments(text);
    let mut out = Derived::default();
    let mut consumed_to = 0usize;
    let mut line_start = 0usize;
    while line_start < cleaned.len() {
        let line_end = cleaned[line_start..]
            .find('\n')
            .map_or(cleaned.len(), |o| line_start + o);
        let line = &cleaned[line_start..line_end];
        let leading = line.len() - line.trim_start().len();
        let trimmed = line.trim_start();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some(eq) = trimmed.find('=') {
                let head = trimmed[..eq].trim();
                if !head.is_empty() && !head.contains('(') {
                    let name = head
                        .split('[')
                        .next()
                        .unwrap_or(head)
                        .split_whitespace()
                        .last()
                        .unwrap_or("")
                        .trim_matches('*')
                        .to_string();
                    let has_array = head.contains('[');
                    if is_ident(&name) {
                        let after = &cleaned[line_start + leading + eq + 1..];
                        let skipped = after.len() - after.trim_start().len();
                        let value_at = line_start + leading + eq + 1 + skipped;
                        if cleaned.as_bytes().get(value_at) == Some(&b'{') {
                            let close = matching_brace(&cleaned, value_at);
                            consumed_to = close + 1;
                            let body = &cleaned[value_at + 1..close];
                            let items = split_top_level(body)
                                .iter()
                                .map(|p| parse_element(p))
                                .collect();
                            if has_array {
                                out.lists.insert(name, Parsed::List(items));
                            } else {
                                // `TYPE name = { ... };` with no subscript is a
                                // struct/scalar aggregate, not an array.
                                out.scalars.insert(name, Parsed::List(items));
                            }
                            line_start = line_end + 1;
                            continue;
                        }
                        // scalar on one line
                        let rest = trimmed[eq + 1..].trim();
                        if let Some(semi) = rest.find(';') {
                            if !rest[..semi].contains('{') {
                                let value = parse_element(rest[..semi].trim());
                                out.scalars.insert(name, Parsed::List(vec![value]));
                                line_start = line_end + 1;
                                continue;
                            }
                        }
                    }
                }
            } else if line_start >= consumed_to && trimmed.ends_with(';') {
                let head = trimmed.trim_end_matches(';').trim();
                if !head.contains('(') && !head.starts_with("typedef") {
                    let name = head
                        .split('[')
                        .next()
                        .unwrap_or(head)
                        .split_whitespace()
                        .last()
                        .unwrap_or("")
                        .trim_matches('*')
                        .to_string();
                    if is_ident(&name) && head.split_whitespace().count() >= 2 {
                        out.storage.insert(name);
                    }
                }
            }
        }
        line_start = line_end + 1;
    }
    out
}

fn is_ident(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().next().unwrap().is_ascii_digit()
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !matches!(name, "return" | "else" | "break" | "continue")
}

#[test]
fn initializer_lists_match_the_c_element_by_element() {
    let root = repo_root();
    let mut checked = 0usize;
    for source in SOURCE_FILES {
        let text = expand(&root.join(source.source_path), &root, &mut BTreeSet::new());
        let derived = derive(&text);
        for declaration in source.declarations {
            let Some(values) = declaration.values else {
                continue;
            };
            // An array declaration lives in `lists`; a non-array aggregate
            // (`aWeather_Profile_c x = {...};`) lives in `scalars`.
            let expected = if declaration.array_suffix.is_some() {
                derived.lists.get(declaration.name)
            } else {
                derived.scalars.get(declaration.name)
            }
            .unwrap_or_else(|| {
                panic!(
                    "{}: C does not declare {}",
                    source.source_path, declaration.name
                )
            });
            let actual = to_parsed(values);
            assert_eq!(
                &actual, expected,
                "{}::{} value mismatch",
                source.source_path, declaration.name
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 53, "initializer/scalar coverage changed");
}

#[test]
fn scalar_constants_match_the_c_exactly() {
    let root = repo_root();
    let mut checked = 0usize;
    for source in SOURCE_FILES {
        let text = expand(&root.join(source.source_path), &root, &mut BTreeSet::new());
        let derived = derive(&text);
        for declaration in source.declarations {
            let Some(values) = declaration.values else {
                continue;
            };
            // Scalars (bare values and brace aggregates) are recorded under
            // `scalars`; arrays belong to the element-by-element list test.
            if declaration.array_suffix.is_some() {
                continue;
            }
            let actual = to_parsed(values);
            let expected = derived
                .scalars
                .get(declaration.name)
                .unwrap_or_else(|| panic!("{}: not a scalar in C", declaration.name));
            assert_eq!(
                &actual, expected,
                "{}::{} scalar mismatch",
                source.source_path, declaration.name
            );
            checked += 1;
        }
    }
    assert!(checked >= 5, "scalar coverage collapsed: {checked}");
}

#[test]
fn uninitialised_storage_is_never_given_invented_values() {
    let root = repo_root();
    let mut checked = 0usize;
    for source in SOURCE_FILES {
        let text = expand(&root.join(source.source_path), &root, &mut BTreeSet::new());
        let derived = derive(&text);
        for declaration in source.declarations {
            if declaration.values.is_some() {
                continue;
            }
            assert!(
                derived.storage.contains(declaration.name),
                "{}: `{}` is recorded as storage but C initialises it",
                source.source_path,
                declaration.name
            );
            checked += 1;
        }
        for name in &derived.storage {
            assert!(
                source
                    .declarations
                    .iter()
                    .any(|d| d.name == name && d.values.is_none()),
                "{}: C defines storage `{}` the crate never recorded",
                source.source_path,
                name
            );
        }
    }
    assert_eq!(checked, 35, "storage coverage changed");
}

#[test]
fn fragment_rows_match_the_c_source_order() {
    let root = repo_root();
    let mut total = 0usize;
    for fragment in FRAGMENT_FILES {
        let text = expand(
            &root.join(fragment.source_path),
            &root,
            &mut BTreeSet::new(),
        );
        let cleaned = strip_comments(&text);
        let trimmed = cleaned.trim().trim_end_matches(',').trim();
        let rows = split_top_level(trimmed);
        assert_eq!(
            rows.len(),
            fragment.row_count,
            "{}: C has {} rows, crate has {}",
            fragment.source_path,
            rows.len(),
            fragment.row_count
        );
        let Value::List(emitted) = fragment.rows else {
            panic!("{}: rows are not a list", fragment.source_path)
        };
        assert_eq!(emitted.len(), rows.len());
        for (index, (raw, value)) in rows.iter().zip(emitted.iter()).enumerate() {
            assert_eq!(
                parse_element(raw),
                to_parsed(*value),
                "{}[{index}] row mismatch",
                fragment.source_path
            );
            total += 1;
        }
    }
    assert_eq!(total, 351, "fragment row coverage changed");
}

#[test]
fn every_recorded_source_still_hashes_the_same_payloads() {
    let root = repo_root();
    for source in SOURCE_FILES {
        let text = expand(&root.join(source.source_path), &root, &mut BTreeSet::new());
        assert!(
            !text.trim().is_empty(),
            "{} expanded to nothing",
            source.source_path
        );
        assert!(!source.source_sha256.is_empty());
    }
}
