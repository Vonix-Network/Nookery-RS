//! Parity gate for the generated NPC-data tables.
//!
//! The crate's unit tests assert shape against its own generated data, which
//! cannot detect a wrong *value*.  This test is a second, independent reader:
//! it re-reads every portable `src/data/npc/*.c` translation unit with its own
//! tokenizer and re-derives the declaration inventory, then compares it against
//! what the crate emitted — element by element, not by count.
//!
//! The gate is written independently of `tools/generate.py` on purpose: sharing
//! the generator's parser would only prove the parser agrees with itself.  Where
//! the two disagree about what counts as part of a value the gate fails loudly,
//! because that disagreement is itself a defect.
//!
//! `every_value_matches_the_c_source` is the gate.  Its negative control runs in
//! `tools/test_parity_mutation.py`, which plants a mutation in a copied source
//! and requires this test to fail.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use nookery_npc_data::{SOURCE_FILES, Value};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate is under repo/rust")
        .to_path_buf()
}

fn strip_comments(source: &str) -> String {
    let bytes = source.as_bytes();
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
        } else if bytes[index] == b'"' {
            out.push('"');
            index += 1;
            while index < bytes.len() {
                if bytes[index] == b'\\' {
                    out.push_str(&source[index..(index + 2).min(bytes.len())]);
                    index += 2;
                    continue;
                }
                out.push(source[index..].chars().next().unwrap());
                let done = bytes[index] == b'"';
                index += 1;
                if done {
                    break;
                }
            }
        } else {
            let ch = source[index..].chars().next().unwrap();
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

/// One parsed initializer element, mirroring the crate's `Value` exactly.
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
    let mut current = String::new();
    let (mut braces, mut brackets, mut parens) = (0i32, 0i32, 0i32);
    let mut quote: Option<char> = None;
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if let Some(active) = quote {
            current.push(ch);
            if ch == '\\' && index + 1 < chars.len() {
                current.push(chars[index + 1]);
                index += 2;
                continue;
            }
            if ch == active {
                quote = None;
            }
            index += 1;
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                current.push(ch);
            }
            '{' => {
                braces += 1;
                current.push(ch);
            }
            '}' => {
                braces -= 1;
                current.push(ch);
            }
            '[' => {
                brackets += 1;
                current.push(ch);
            }
            ']' => {
                brackets -= 1;
                current.push(ch);
            }
            '(' => {
                parens += 1;
                current.push(ch);
            }
            ')' => {
                parens -= 1;
                current.push(ch);
            }
            ',' if braces == 0 && brackets == 0 && parens == 0 => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
        index += 1;
    }
    parts.push(current);
    parts
        .into_iter()
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

fn parse_element(text: &str) -> Parsed {
    let text = text.trim();
    if text.starts_with('{') {
        assert!(text.ends_with('}'), "unbalanced nested initializer: {text}");
        let inner = &text[1..text.len() - 1];
        return Parsed::List(
            split_top_level(inner)
                .iter()
                .map(|p| parse_element(p))
                .collect(),
        );
    }
    let body = text.trim_end_matches(['u', 'U', 'l', 'L']);
    if let Some(rest) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        if let Ok(value) = i128::from_str_radix(&rest.replace('_', ""), 16) {
            return Parsed::Integer(value);
        }
    }
    if let Some(rest) = body.strip_prefix("-0x") {
        if let Ok(value) = i128::from_str_radix(&rest.replace('_', ""), 16) {
            return Parsed::Integer(-value);
        }
    }
    if let Ok(value) = body.parse::<i128>() {
        return Parsed::Integer(value);
    }
    if is_float_literal(text) {
        return Parsed::Float(text.to_string());
    }
    Parsed::Token(text.to_string())
}

fn is_float_literal(text: &str) -> bool {
    let trimmed = text.trim_end_matches(['f', 'F']);
    if trimmed == text && !text.contains('.') {
        return false;
    }
    trimmed.parse::<f64>().is_ok()
        && (trimmed.contains('.') || trimmed.contains('e') || trimmed.contains('E'))
}

fn matching_brace(source: &str, open: usize) -> usize {
    let bytes = source.as_bytes();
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
            b'"' => {
                index += 1;
                while index < bytes.len() && bytes[index] != b'"' {
                    if bytes[index] == b'\\' {
                        index += 1;
                    }
                    index += 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    panic!("unclosed initializer at byte {open}");
}

/// Re-derive `(name -> parsed initializer)` from one C translation unit.
fn derived_declarations(source: &str) -> BTreeMap<String, Parsed> {
    let cleaned = strip_comments(source);
    let mut found = BTreeMap::new();
    let mut line_start = 0usize;
    while line_start < cleaned.len() {
        let line_end = cleaned[line_start..]
            .find('\n')
            .map_or(cleaned.len(), |offset| line_start + offset);
        let line = &cleaned[line_start..line_end];
        if let Some(result) = declaration_on_line(&cleaned, line, line_start) {
            found.insert(result.0, result.1);
        }
        line_start = line_end + 1;
    }
    found
}

/// Try to read a complete `TYPE name[...] = { ... };` starting on this line.
fn declaration_on_line(cleaned: &str, line: &str, line_start: usize) -> Option<(String, Parsed)> {
    let leading = line.len() - line.trim_start().len();
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('}') {
        return None;
    }
    let equals = trimmed.find('=')?;
    let head = trimmed[..equals].trim();
    if head.is_empty() || head.ends_with('=') || head.contains("==") {
        return None;
    }
    // The declarator is the last identifier in the head, before any array suffix.
    let head_no_array = head.split('[').next()?.trim();
    let name = head_no_array
        .split_whitespace()
        .last()?
        .trim_matches('*')
        .trim();
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    if name.chars().next()?.is_ascii_digit() || name == "return" {
        return None;
    }
    // The opening brace may follow on the same line or the next one: the C
    // sources write both `x[] = {` and `x = \n\t{`.  Skip whitespace only, so a
    // `= some_expression;` statement is still rejected.
    let after_equals = line_start + leading + equals + 1;
    let open =
        after_equals + cleaned[after_equals..].len() - cleaned[after_equals..].trim_start().len();
    if cleaned.as_bytes().get(open) != Some(&b'{') {
        return None;
    }
    let close = matching_brace(cleaned, open);
    let body = &cleaned[open + 1..close];
    let items = split_top_level(body)
        .iter()
        .map(|part| parse_element(part))
        .collect();
    Some((name.to_string(), Parsed::List(items)))
}

fn to_parsed(value: Value) -> Parsed {
    match value {
        Value::Integer(v) => Parsed::Integer(v),
        Value::Float(v) => Parsed::Float(v.to_string()),
        Value::Token(v) => Parsed::Token(v.to_string()),
        Value::List(items) => Parsed::List(items.iter().map(|item| to_parsed(*item)).collect()),
    }
}

#[test]
fn every_generated_source_exists_and_hashes_identically() {
    let root = repo_root();
    for source in SOURCE_FILES {
        let path = root.join(source.source_path);
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", source.source_path));
        assert_eq!(
            bytes.len(),
            source.source_bytes,
            "{} byte length drifted",
            source.source_path
        );
        assert_eq!(
            sha256_hex(&bytes),
            source.source_sha256,
            "{} content drifted from its manifest hash",
            source.source_path
        );
    }
}

/// The gate: every emitted value must equal what the C source says.
#[test]
fn every_value_matches_the_c_source() {
    let root = repo_root();
    let mut checked_declarations = 0usize;
    let mut checked_elements = 0usize;
    for source in SOURCE_FILES {
        let path = root.join(source.source_path);
        let text =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", source.source_path));
        let derived = derived_declarations(&text);
        assert_eq!(
            derived.len(),
            source.declarations.len(),
            "{}: C declares {} symbols, crate emitted {}",
            source.source_path,
            derived.len(),
            source.declarations.len()
        );
        for declaration in source.declarations {
            let expected = derived.get(declaration.name).unwrap_or_else(|| {
                panic!(
                    "{}: crate emitted `{}` which the C does not declare",
                    source.source_path, declaration.name
                )
            });
            let actual = to_parsed(declaration.values);
            assert_eq!(
                &actual, expected,
                "{}::{} value mismatch\n  crate: {:?}\n  C    : {:?}",
                source.source_path, declaration.name, actual, expected
            );
            checked_declarations += 1;
            checked_elements += count_elements(expected);
        }
    }
    assert_eq!(checked_declarations, 1464, "declaration coverage changed");
    assert!(
        checked_elements > 100_000,
        "element coverage collapsed: {checked_elements}"
    );
}

fn count_elements(value: &Parsed) -> usize {
    match value {
        Parsed::List(items) => 1 + items.iter().map(count_elements).sum::<usize>(),
        _ => 1,
    }
}

/// The portable set must be exactly `src/data/npc/*.c`, never the disc subtree.
#[test]
fn the_portable_set_excludes_the_disc_derived_subtree() {
    let root = repo_root();
    let mut on_disk = Vec::new();
    for entry in fs::read_dir(root.join("src/data/npc")).expect("npc dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|ext| ext == "c") {
            on_disk.push(path);
        }
    }
    on_disk.sort();
    assert_eq!(on_disk.len(), 248, "portable NPC source count changed");
    let emitted: Vec<&str> = SOURCE_FILES.iter().map(|s| s.source_path).collect();
    assert_eq!(emitted.len(), on_disk.len());
    for path in on_disk {
        let rel = path
            .strip_prefix(&root)
            .expect("under root")
            .to_string_lossy()
            .replace('\\', "/");
        assert!(
            emitted.contains(&rel.as_str()),
            "{} is a portable source the crate never emitted",
            rel
        );
    }
}

fn sha256_hex(data: &[u8]) -> String {
    // FIPS 180-4 SHA-256, verified against the canonical test vectors below.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

/// A digest helper compared against itself always passes: pin it to the
/// canonical FIPS 180-4 vectors so a broken table cannot hide.
#[test]
fn sha256_helper_matches_the_canonical_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}
