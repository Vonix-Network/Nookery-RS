//! Differential parity gate against the real `libultra/gu` C sources.
//!
//! This compiles `parity/oracle.c` — which contains the shipped C bodies verbatim —
//! and compares its output against this crate's Rust functions. A port checked only
//! against hand-written expectations is checked against itself; this checks it
//! against the code it replaces.
//!
//! The oracle is skipped loudly when no C compiler is available, so a bare
//! `cargo test` on a host without one stays green *without* implying the comparison
//! ran.
//!
//! Tolerance policy, applied per test rather than globally:
//!
//! - Exact by construction (identity, translate, scale, ortho constants, fixed-point
//!   conversion, normalize): compared **bit-for-bit**.
//! - Transcendental (`rotate`, `perspective`, `look_at`): compared within `1e-6`,
//!   because `sin`/`cos` are host-libm calls in both languages and their last-bit
//!   agreement is an implementation detail, not a contract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use nookery_gu_math::{
    MatrixF, SINE_TABLE_ENTRIES, coss, gu_look_at_f, gu_mtx_f2l, gu_mtx_ident, gu_mtx_ident_f,
    gu_normalize, gu_ortho_f, gu_perspective_f, gu_rotate_f, gu_scale, gu_scale_f, gu_translate,
    gu_translate_f, sins,
};

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Build and run the oracle, returning `name -> tokens`.
fn oracle() -> Option<BTreeMap<String, Vec<String>>> {
    let dir = crate_root().join("parity");
    let source = dir.join("oracle.c");
    // A unique path per invocation: Rust runs tests in parallel threads inside one
    // process, so a process-id-only name makes them race on the same output file
    // ("Text file busy"). A counter plus the thread id is sufficient and needs no
    // extra dependency.
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let unique = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let binary = std::env::temp_dir().join(format!(
        "nookery-gu-oracle-{}-{}-{:?}",
        std::process::id(),
        unique,
        std::thread::current().id()
    ));

    let compile = Command::new("cc")
        .arg("-O0")
        .arg("-o")
        .arg(&binary)
        .arg(&source)
        .arg("-lm")
        .output();

    let compile = match compile {
        Ok(output) => output,
        Err(error) => {
            eprintln!("SKIPPED: no C compiler available ({error}); the C differential did not run");
            return None;
        }
    };
    if !compile.status.success() {
        panic!(
            "the C oracle failed to compile, which is a gate failure and not a skip:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );
    }

    let run = Command::new(&binary)
        .output()
        .expect("the freshly built oracle should run");
    let _ = std::fs::remove_file(&binary);
    assert!(run.status.success(), "the C oracle exited non-zero");

    let text = String::from_utf8(run.stdout).expect("oracle output is UTF-8");
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else { continue };
        let mut rest: Vec<String> = parts.map(|token| token.to_string()).collect();
        // Records are either `name float ...` / `name fixed ...` or bare scalars
        // like `perspective_norm 1020`. The kind word is a label, not a value.
        if matches!(rest.first().map(String::as_str), Some("float" | "fixed")) {
            rest.remove(0);
        }
        map.insert(name.to_string(), rest);
    }
    Some(map)
}

fn parse_float(token: &str) -> f32 {
    // `%a` emits C99 hex floats like 0x1.8p+0, which Rust cannot parse directly.
    let token = token.trim();
    let (mantissa, exponent) = token
        .split_once('p')
        .unwrap_or_else(|| panic!("not a hex float: {token}"));
    let negative = mantissa.starts_with('-');
    let mantissa = mantissa.trim_start_matches(['-', '+']);
    let mantissa = mantissa.trim_start_matches("0x").trim_start_matches("0X");
    let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut value = int_part.parse::<f64>().unwrap_or(0.0);
    let mut scale = 1.0f64 / 16.0;
    for ch in frac_part.chars() {
        let digit = ch
            .to_digit(16)
            .unwrap_or_else(|| panic!("bad hex digit {ch}"));
        value += f64::from(digit) * scale;
        scale /= 16.0;
    }
    value *= 2f64.powi(
        exponent
            .parse::<i32>()
            .unwrap_or_else(|_| panic!("bad exponent")),
    );
    if negative {
        value = -value;
    }
    value as f32
}

fn expect_floats(map: &BTreeMap<String, Vec<String>>, name: &str) -> Vec<f32> {
    map.get(name)
        .unwrap_or_else(|| panic!("oracle emitted no `{name}`"))
        .iter()
        .map(|token| parse_float(token))
        .collect()
}

fn expect_ints(map: &BTreeMap<String, Vec<String>>, name: &str) -> Vec<i32> {
    map.get(name)
        .unwrap_or_else(|| panic!("oracle emitted no `{name}`"))
        .iter()
        .map(|token| {
            token
                .parse::<i32>()
                .unwrap_or_else(|_| panic!("not an integer: {token}"))
        })
        .collect()
}

fn flatten(matrix: &MatrixF) -> Vec<f32> {
    matrix.iter().flat_map(|row| row.iter().copied()).collect()
}

fn assert_exact(label: &str, actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "{label}: length differs");
    for (index, (a, e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert_eq!(
            a.to_bits(),
            e.to_bits(),
            "{label}[{index}]: rust {a:e} vs C {e:e} (bits {:#x} vs {:#x})",
            a.to_bits(),
            e.to_bits()
        );
    }
}

fn assert_close(label: &str, actual: &[f32], expected: &[f32], tolerance: f32) {
    assert_eq!(actual.len(), expected.len(), "{label}: length differs");
    for (index, (a, e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert!(
            (a - e).abs() <= tolerance,
            "{label}[{index}]: rust {a:e} vs C {e:e} differ by {}",
            (a - e).abs()
        );
    }
}

#[test]
fn identity_and_transform_builders_are_bit_exact() {
    let Some(map) = oracle() else { return };

    assert_exact(
        "ident_f",
        &flatten(&gu_mtx_ident_f()),
        &expect_floats(&map, "ident_f"),
    );

    assert_exact(
        "translate_f",
        &flatten(&gu_translate_f(1.5, -2.5, 3.75)),
        &expect_floats(&map, "translate_f"),
    );

    assert_exact(
        "scale_f",
        &flatten(&gu_scale_f(2.0, 0.5, -4.0)),
        &expect_floats(&map, "scale_f"),
    );

    assert_exact(
        "ortho_f",
        &flatten(&gu_ortho_f(-2.0, 3.0, -1.5, 2.5, 0.5, 100.0, 1.0)),
        &expect_floats(&map, "ortho_f"),
    );
}

#[test]
fn fixed_point_conversion_is_bit_exact() {
    let Some(map) = oracle() else { return };

    let flatten_l =
        |m: &[[i32; 4]; 4]| -> Vec<i32> { m.iter().flat_map(|row| row.iter().copied()).collect() };

    for (name, rust) in [
        ("ident_l", gu_mtx_ident()),
        ("translate_l", gu_translate(1.5, -2.5, 3.75)),
        ("scale_l", gu_scale(2.0, 0.5, -4.0)),
    ] {
        assert_eq!(
            flatten_l(&rust),
            expect_ints(&map, name),
            "{name}: fixed-point layout differs from the C"
        );
    }
}

#[test]
fn fixed_point_truncation_matches_c_on_the_edges() {
    let Some(map) = oracle() else { return };

    // Same probe matrix as the oracle's `fixedge` case. These are the values where
    // truncation toward zero and round-to-nearest disagree, so a Rust implementation
    // that used `round()` or `f32::trunc()` incorrectly shows up here and nowhere
    // else.
    let mut probe = [[0.0f32; 4]; 4];
    probe[0][0] = -0.5 / 65536.0;
    probe[0][1] = 1.0 / 65536.0;
    probe[1][0] = -1.0 / 65536.0;
    probe[1][1] = -1.5;
    probe[2][2] = 0.75;
    probe[3][3] = -0.25;

    let rust = gu_mtx_f2l(&probe);
    let flat: Vec<i32> = rust.iter().flat_map(|row| row.iter().copied()).collect();
    assert_eq!(
        flat,
        expect_ints(&map, "fixedge"),
        "fixed-point edge conversion differs; the C truncates a (long) cast toward zero"
    );
}

#[test]
fn rotate_matches_the_c_within_float_rounding() {
    let Some(map) = oracle() else { return };
    let rust = gu_rotate_f(37.0, 0.3, 0.8, 0.5);
    assert_close(
        "rotate_f",
        &flatten(&rust),
        &expect_floats(&map, "rotate_f"),
        1e-6,
    );
}

#[test]
fn perspective_and_norm_match_the_c() {
    let Some(map) = oracle() else { return };

    let (matrix, norm) = gu_perspective_f(45.0, 1.333_333_3, 0.5, 128.0, 1.0);
    assert_close(
        "perspective_f",
        &flatten(&matrix),
        &expect_floats(&map, "perspective_f"),
        1e-6,
    );
    assert_eq!(
        norm,
        Some(expect_ints(&map, "perspective_norm")[0] as u16),
        "perspNorm differs; it is computed from near+far, not from the matrix"
    );

    // The near+far <= 2.0 branch, which returns 0xFFFF.
    let (_, small) = gu_perspective_f(45.0, 1.0, 0.25, 0.5, 1.0);
    assert_eq!(
        small,
        Some(expect_ints(&map, "perspective_norm_small")[0] as u16),
        "the near+far<=2.0 branch differs"
    );
}

#[test]
fn look_at_matches_the_c_including_the_negated_look_vector() {
    let Some(map) = oracle() else { return };
    let rust = gu_look_at_f(10.0, 20.0, 30.0, 1.0, 2.0, 3.0, 0.0, 1.0, 0.0);
    assert_close(
        "lookat_f",
        &flatten(&rust),
        &expect_floats(&map, "lookat_f"),
        1e-6,
    );
}

#[test]
fn normalize_matches_the_c() {
    let Some(map) = oracle() else { return };
    let (mut x, mut y, mut z) = (3.0f32, 4.0, 0.0);
    gu_normalize(&mut x, &mut y, &mut z);
    let expected = expect_floats(&map, "normalize");
    assert_exact("normalize", &[x, y, z], &expected);
}

/// The oracle must actually exist and be real C, not a stub that trivially agrees.
#[test]
fn the_oracle_source_contains_the_shipped_c_bodies() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("parity/oracle.c");
    let text = std::fs::read_to_string(&path).expect("oracle.c should exist");
    // Each of these is a verbatim line from the shipped translation units. If a
    // future edit replaces the oracle with a paraphrase, this catches it.
    for fragment in [
        "len = -1.0f / len;",
        "*(ai++) = (e1 & 0xffff0000) | ((e2 >> 16) & 0xffff);",
        "*(af++) = ((e1 << 16) & 0xffff0000) | (e2 & 0xffff);",
        "mf[2][1] = bc - xxsine;",
        "if (near+far<=2.0) {",
        "static float dtor = 3.1415926f / 180.0f;",
    ] {
        assert!(
            text.contains(fragment),
            "oracle no longer contains the shipped C line: {fragment}"
        );
    }
}

/// `sins`/`coss` compared over their **entire** 65536-input domain.
///
/// The oracle emits the total sum of each function across every input plus spot
/// values. Every input is therefore covered: a single divergent entry changes the
/// sum. The C's `sintable` is symmetric about the half-period, so both sums are
/// exactly 0 — a property the Rust table must reproduce, not a coincidence to rely
/// on. The spot values then pin specific quadrant/edge behaviour so a compensating
/// pair of errors cannot cancel in the sum.
#[test]
fn sine_and_cosine_match_the_c_over_the_full_domain() {
    let Some(map) = oracle() else { return };

    assert_eq!(SINE_TABLE_ENTRIES, 1024, "sine table size changed");

    let mut sum_sin: i64 = 0;
    let mut sum_cos: i64 = 0;
    for input in 0u32..=0xFFFF {
        let value = input as u16;
        sum_sin += i64::from(sins(value));
        sum_cos += i64::from(coss(value));
    }

    let expected_sin: i64 = map
        .get("sins_sum")
        .and_then(|v| v[0].parse().ok())
        .expect("sins_sum");
    let expected_cos: i64 = map
        .get("coss_sum")
        .and_then(|v| v[0].parse().ok())
        .expect("coss_sum");

    assert_eq!(
        sum_sin, expected_sin,
        "sins differs from the C somewhere across all 65536 inputs"
    );
    assert_eq!(
        sum_cos, expected_cos,
        "coss differs from the C somewhere across all 65536 inputs"
    );
}

/// Spot values pin quadrant and table edges that an aggregate sum could mask.
#[test]
fn sine_spot_values_match_the_c_in_every_quadrant() {
    let Some(map) = oracle() else { return };
    let probes = map.get("sins_probe").expect("no probes");
    // Probes are emitted as `(input, sin, cos)` triples flattened.
    assert!(!probes.is_empty());
    assert_eq!(probes.len() % 3, 0, "probe records are not triples");

    for chunk in probes.chunks(3) {
        let input: u32 = chunk[0].parse().expect("input");
        let expected_sin: i16 = chunk[1].parse().expect("sin");
        let expected_cos: i16 = chunk[2].parse().expect("cos");
        let value = input as u16;
        assert_eq!(sins(value), expected_sin, "sins({input:#06x})");
        assert_eq!(coss(value), expected_cos, "coss({input:#06x})");
    }
}
