//! Source-grounded data tables for the last portable data-only C units.
//!
//! These 34 translation units hold data but no behaviour: no `return`, no control
//! flow, no function body. They are what remains after the field, model, npc,
//! item, scene and furniture families were ported, and they span several owning
//! directories rather than one family:
//!
//! - `src/data/titledemo`, `src/data/combi`, `src/data/player` — demo, town and
//!   player-joint tables
//! - `src/actor`, `src/actor/npc`, `src/bg_item` — actor and background-item tables
//! - `src/game` — texture, display-list and scene-status tables
//! - `src/static/jaudio_NES` — audio constants, tables and mix-rate data
//! - `src/static/MSL_C.PPCEABI.bare.H`, `src/static/libu64` — libc/libultra data
//! - `src/system` — stack and dynamic-layout buffers
//!
//! # Payload includes
//!
//! Six units are thin `.c` wrappers over checked-in `.c_inc` payloads. Those
//! includes are **not** disc-generated — they are part of the tree — so the
//! generator expands them and transcribes the resulting declarations. A unit's
//! recorded `source_sha256` covers every payload file, so changing an include
//! changes the hash.
//!
//! # Representation
//!
//! Same [`Value`] tree the other data crates use: integers at `i128` so no source
//! value is truncated by a host width the N64 target does not share, float
//! literals kept as text, and C identifiers recorded as symbol identities rather
//! than host pointers.
//!
//! This is a data plane, not a runtime port. The C oracle remains the build's
//! source of truth.

/// One initializer value, in source order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    /// A signed integer literal, represented without truncation.
    Integer(i128),
    /// A floating-point literal, preserved as written (including any `f` suffix).
    Float(&'static str),
    /// An identifier, reference, `NULL`, or macro expression from the C source.
    Token(&'static str),
    /// A brace-delimited nested initializer.
    List(&'static [Value]),
}

/// One literal declaration in a data-only source unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Declaration {
    /// C identifier, including the original case and spelling.
    pub name: &'static str,
    /// C declaration type after storage qualifiers are removed.
    pub c_type: &'static str,
    /// The array suffix exactly as written (`"[][7]"`), or `None` for a scalar.
    pub array_suffix: Option<&'static str>,
    /// Number of top-level initializer elements.
    pub entry_count: usize,
    /// SHA-256 of the canonical parsed initializer tree, or `"storage"` for an
    /// uninitialised definition that C zero-fills.
    pub values_sha256: &'static str,
    /// The source-order initializer tree, or `None` for uninitialised storage.
    pub values: Option<Value>,
}

/// A fragment unit: bare initializer rows belonging to a declaration owned by
/// another translation unit.
///
/// The five `*_anime.c` files are `#include`d inside another NPC file's
/// initializer, so they have no declaration head of their own. They are recorded
/// as rows rather than assigned an invented symbol name the C never declares.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FragmentFile {
    /// Repository-relative path of the fragment file.
    pub source_path: &'static str,
    /// Total byte length of the fragment plus every payload it includes.
    pub source_bytes: usize,
    /// SHA-256 over every payload file in sorted path order.
    pub source_sha256: &'static str,
    /// Number of top-level rows.
    pub row_count: usize,
    /// The rows, in source order, as a list of nested initializers.
    pub rows: Value,
}

/// One source unit, its payload includes, and its declarations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceFile {
    /// Repository-relative path of the `.c` unit.
    pub source_path: &'static str,
    /// Total byte length of the unit plus every payload it includes.
    pub source_bytes: usize,
    /// SHA-256 over every payload file in sorted path order.
    pub source_sha256: &'static str,
    /// Every file whose bytes the transcription covers, `.c` first by path.
    pub payloads: &'static [&'static str],
    /// Declarations in source order.
    pub declarations: &'static [Declaration],
}

mod generated;

pub use generated::{FRAGMENT_FILES, SOURCE_FILES};

/// The checked-in source manifest, useful to external audit tooling.
pub const SOURCE_MANIFEST: &str = include_str!("../SOURCE_MANIFEST.toml");

/// Find one generated source unit by repository-relative path.
#[must_use]
pub fn source_file(path: &str) -> Option<&'static SourceFile> {
    SOURCE_FILES
        .iter()
        .find(|source| source.source_path == path)
}

/// Find one declaration by source path and symbol name.
#[must_use]
pub fn declaration(source_path: &str, symbol: &str) -> Option<&'static Declaration> {
    source_file(source_path)?
        .declarations
        .iter()
        .find(|declaration| declaration.name == symbol)
}

/// Total number of declarations across every unit.
#[must_use]
pub fn declaration_total() -> usize {
    SOURCE_FILES
        .iter()
        .map(|source| source.declarations.len())
        .sum()
}

/// Find one fragment unit by repository-relative path.
#[must_use]
pub fn fragment_file(path: &str) -> Option<&'static FragmentFile> {
    FRAGMENT_FILES
        .iter()
        .find(|fragment| fragment.source_path == path)
}

/// Total number of fragment rows across every fragment unit.
#[must_use]
pub fn fragment_row_total() -> usize {
    FRAGMENT_FILES
        .iter()
        .map(|fragment| fragment.row_count)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::{SOURCE_FILES, declaration, declaration_total, source_file};

    use super::{FRAGMENT_FILES, fragment_row_total};

    #[test]
    fn the_expected_units_are_present() {
        assert_eq!(SOURCE_FILES.len(), 23, "portable unit count changed");
        assert_eq!(FRAGMENT_FILES.len(), 5, "fragment count changed");
        assert_eq!(declaration_total(), 88, "declaration total changed");
        assert_eq!(fragment_row_total(), 351, "fragment row total changed");
    }

    #[test]
    fn source_paths_are_unique_and_sorted() {
        let mut previous: Option<&str> = None;
        for source in SOURCE_FILES {
            if let Some(last) = previous {
                assert!(
                    last < source.source_path,
                    "{} not after {}",
                    source.source_path,
                    last
                );
            }
            previous = Some(source.source_path);
        }
    }

    #[test]
    fn every_unit_declares_at_least_one_symbol() {
        for source in SOURCE_FILES {
            assert!(
                !source.declarations.is_empty(),
                "{} has no declarations",
                source.source_path
            );
        }
    }

    #[test]
    fn payload_lists_include_the_unit_itself() {
        for source in SOURCE_FILES {
            assert!(
                source.payloads.contains(&source.source_path),
                "{} does not list itself as a payload",
                source.source_path
            );
        }
    }

    #[test]
    fn lookup_by_path_and_symbol_resolves() {
        let first = SOURCE_FILES.first().expect("at least one unit");
        assert!(source_file(first.source_path).is_some());
        let symbol = first.declarations.first().expect("at least one symbol");
        let found = declaration(first.source_path, symbol.name).expect("declaration lookup");
        assert_eq!(found.values_sha256, symbol.values_sha256);
    }
}
