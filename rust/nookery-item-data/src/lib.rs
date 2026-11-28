//! Source-grounded item data tables from the C oracle.
//!
//! This crate now covers the whole portable `src/data/item/` family: all **12**
//! price tables and all **58** item-list declarations across the five list
//! sources. Every other file under that directory carries only disc-derived
//! payload includes.
//!
//! # Price tables
//!
//! The generated `u16` slices preserve the C declaration order, duplicate values,
//! `unsigned short` width, and terminating `-1` initializer. In Rust, that C
//! conversion is represented by the exact `u16` value `65535` (`0xFFFF`).
//!
//! # Item lists
//!
//! The list sources hold `mActor_name_t` entries that mix bare hex ids,
//! `FTR_START(...)` macro calls and the `EMPTY_NO` sentinel. Those are emitted as
//! source-order **token** slices (`&[&str]`), keeping each entry's exact spelling.
//! A macro call is deliberately not expanded: expansion needs the real name table
//! and would replace a symbol identity with a number this crate did not derive.
//! The one list declaration whose every entry is a plain integer
//! (`u8 cloth_season_cnt[]`) is emitted as a numeric slice instead, because
//! rendering it as text would change its type.
//!
//! The generated source and manifest are checked by two test binaries: `parity`
//! pins the original five-table slice against a fixed oracle, and `full_scope`
//! re-reads all 18 portable sources with an independent parser and compares every
//! element.

mod generated;

pub use generated::{
    BINSEN_PRICE_TABLE, CARPET_PRICE_TABLE, CLOTH_PRICE_TABLE, DIARY_PRICE_TABLE, FISH_PRICE_TABLE,
    FOOD_PRICE_TABLE, FTR_PRICE_TABLE, INSECT_PRICE_TABLE, LIST_MANIFEST, ListManifest,
    MD_PRICE_TABLE, PLANT_PRICE_TABLE, SOURCE_MANIFEST, SourceManifest, TOOL_PRICE_TABLE,
    WALL_PRICE_TABLE, binsen_listA, binsen_price_table, carpet_listA, carpet_price_table,
    cloth_listA, cloth_price_table, cloth_season_cnt, diary_price_table, fish_price_table,
    food_price_table, ftr_listA, ftr_price_table, insect_price_table, md_price_table,
    plant_price_table, tool_price_table, wall_listA, wall_price_table,
};

/// The complete set of item-price tables ported by this crate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PriceTable {
    /// `src/data/item/md_price.c`.
    Md,
    /// `src/data/item/plant_price.c`.
    Plant,
    /// `src/data/item/insect_price.c`.
    Insect,
    /// `src/data/item/fish_price.c`.
    Fish,
    /// `src/data/item/food_price.c`.
    Food,
    /// `src/data/item/binsen_price.c`.
    Binsen,
    /// `src/data/item/carpet_price.c`.
    Carpet,
    /// `src/data/item/cloth_price.c`.
    Cloth,
    /// `src/data/item/diary_price.c`.
    Diary,
    /// `src/data/item/ftr_price.c`.
    Furniture,
    /// `src/data/item/tool_price.c`.
    Tool,
    /// `src/data/item/wall_price.c`.
    Wall,
}

impl PriceTable {
    /// Every table, in source-path order.
    pub const ALL: [Self; 12] = [
        Self::Md,
        Self::Plant,
        Self::Insect,
        Self::Fish,
        Self::Food,
        Self::Binsen,
        Self::Carpet,
        Self::Cloth,
        Self::Diary,
        Self::Furniture,
        Self::Tool,
        Self::Wall,
    ];

    /// The exact C symbol represented by this table.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Md => "md_price_table",
            Self::Plant => "plant_price_table",
            Self::Insect => "insect_price_table",
            Self::Fish => "fish_price_table",
            Self::Food => "food_price_table",
            Self::Binsen => "binsen_price_table",
            Self::Carpet => "carpet_price_table",
            Self::Cloth => "cloth_price_table",
            Self::Diary => "diary_price_table",
            Self::Furniture => "ftr_price_table",
            Self::Tool => "tool_price_table",
            Self::Wall => "wall_price_table",
        }
    }

    /// The generated table values, including the C sentinel.
    #[must_use]
    pub const fn values(self) -> &'static [u16] {
        match self {
            Self::Md => md_price_table,
            Self::Plant => plant_price_table,
            Self::Insect => insect_price_table,
            Self::Fish => fish_price_table,
            Self::Food => food_price_table,
            Self::Binsen => binsen_price_table,
            Self::Carpet => carpet_price_table,
            Self::Cloth => cloth_price_table,
            Self::Diary => diary_price_table,
            Self::Furniture => ftr_price_table,
            Self::Tool => tool_price_table,
            Self::Wall => wall_price_table,
        }
    }
}

/// FNV-1a over bytes, used by the source manifest and parity tests.
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// FNV-1a over the table's little-endian `u16` byte representation.
#[must_use]
pub fn values_hash(values: &[u16]) -> u64 {
    let mut bytes_hash = 0xcbf29ce484222325;
    for value in values {
        for byte in value.to_le_bytes() {
            bytes_hash ^= u64::from(byte);
            bytes_hash = bytes_hash.wrapping_mul(0x100000001b3);
        }
    }
    bytes_hash
}

#[cfg(test)]
mod tests {
    use super::{LIST_MANIFEST, PriceTable, SOURCE_MANIFEST};

    #[test]
    fn manifest_covers_each_public_table_once() {
        assert_eq!(SOURCE_MANIFEST.len(), PriceTable::ALL.len());
        for table in PriceTable::ALL {
            let matches = SOURCE_MANIFEST
                .iter()
                .filter(|entry| entry.symbol == table.symbol())
                .count();
            assert_eq!(matches, 1, "missing manifest entry for {}", table.symbol());
        }
    }

    #[test]
    fn every_table_ends_in_the_unsigned_short_sentinel() {
        for table in PriceTable::ALL {
            assert_eq!(table.values().last(), Some(&u16::MAX));
        }
    }

    #[test]
    fn every_price_table_is_populated() {
        for table in PriceTable::ALL {
            assert!(
                table.values().len() > 1,
                "{} has no real values",
                table.symbol()
            );
        }
    }

    #[test]
    fn the_list_manifest_covers_every_list_source() {
        let sources: std::collections::BTreeSet<&str> = LIST_MANIFEST
            .iter()
            .map(|entry| entry.source_path)
            .collect();
        assert_eq!(sources.len(), 5, "expected five list sources");
        for entry in LIST_MANIFEST {
            assert!(
                entry.entry_count > 0,
                "{}::{} is empty",
                entry.source_path,
                entry.symbol
            );
            if entry.numeric {
                assert!(entry.entries.is_empty(), "numeric lists carry no tokens");
            } else {
                assert_eq!(entry.entries.len(), entry.entry_count);
            }
        }
    }
}
