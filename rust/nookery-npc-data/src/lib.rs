//! Source-grounded NPC data tables from the C oracle.
//!
//! `src/data/npc/*.c` carries the villager animation descriptors
//! (`aNPC_Animation_c`), sound-effect tables, feel-effect tables, and the
//! default / house / grow lists.  Each declaration is transcribed in source
//! order as a [`Value`] tree:
//!
//! - [`Value::Integer`] is an integer literal, kept at `i128` so no source value
//!   is truncated by a host integer width the N64 target does not share.
//! - [`Value::Float`] keeps the literal text (`"1.0f"`) rather than a parsed
//!   `f32`, so a value that would round differently is still visible.
//! - [`Value::Token`] is a C identifier or macro expression recorded exactly as
//!   written.  It is a *symbol identity*, not a host pointer, which is why the
//!   relocatable pointer fields in these initializers stay representable.
//! - [`Value::List`] is a brace-delimited nested initializer.
//!
//! Nothing here is a runtime port.  The crate is the data plane: it makes the
//! tables available to Rust under a checked parity gate while the C oracle
//! remains the build's source of truth.  The `model/` subtree is disc-derived
//! and is excluded rather than stubbed.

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

/// One literal declaration in an NPC source file.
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
    /// SHA-256 of the canonical parsed initializer tree.
    pub values_sha256: &'static str,
    /// The complete source-order initializer tree.
    pub values: Value,
}

/// One eligible source file and all of its literal declarations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceFile {
    /// Repository-relative C path.
    pub source_path: &'static str,
    /// Exact source byte length.
    pub source_bytes: usize,
    /// SHA-256 of the exact source bytes.
    pub source_sha256: &'static str,
    /// Declarations in source order.
    pub declarations: &'static [Declaration],
}

mod generated;

pub use generated::SOURCE_FILES;

/// The checked-in source manifest, useful to external audit tooling.
pub const SOURCE_MANIFEST: &str = include_str!("../SOURCE_MANIFEST.toml");

/// Find one generated source by repository-relative path.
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

/// Total number of declarations across every source.
#[must_use]
pub fn declaration_total() -> usize {
    SOURCE_FILES
        .iter()
        .map(|source| source.declarations.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::{SOURCE_FILES, declaration, declaration_total, source_file};

    #[test]
    fn every_source_is_under_the_npc_data_tree() {
        for source in SOURCE_FILES {
            assert!(
                source.source_path.starts_with("src/data/npc/"),
                "unexpected source path {}",
                source.source_path
            );
            assert!(
                !source.source_path.starts_with("src/data/npc/model/"),
                "disc-derived source leaked in: {}",
                source.source_path
            );
        }
    }

    #[test]
    fn every_source_declares_at_least_one_symbol() {
        for source in SOURCE_FILES {
            assert!(
                !source.declarations.is_empty(),
                "{} has no declarations",
                source.source_path
            );
        }
    }

    #[test]
    fn source_paths_are_unique_and_sorted() {
        let mut previous: Option<&str> = None;
        for source in SOURCE_FILES {
            if let Some(last) = previous {
                assert!(
                    last < source.source_path,
                    "{} is not after {}",
                    source.source_path,
                    last
                );
            }
            previous = Some(source.source_path);
        }
    }

    #[test]
    fn lookup_by_path_and_symbol_resolves() {
        let first = SOURCE_FILES.first().expect("at least one source");
        assert!(source_file(first.source_path).is_some());
        let symbol = first.declarations.first().expect("at least one symbol");
        let found = declaration(first.source_path, symbol.name).expect("declaration lookup");
        assert_eq!(found.values_sha256, symbol.values_sha256);
        assert!(declaration_total() > SOURCE_FILES.len());
    }
}
