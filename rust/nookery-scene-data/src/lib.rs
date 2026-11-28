//! Source-grounded scene and furniture data tables.
//!
//! Two disjoint data families live here, and neither is a runtime port:
//!
//! - [`furniture_part3`] — `aFTR_PROFILE` furniture initializers from the final
//!   alphabetical third of `src/furniture/*.c`.
//! - [`scene`] — the `src/data/scene/*.c` scene-word tables (all 51 files, 204
//!   tables, 380 scene words, 99 actor rows, 582 scalar values).
//!
//! # Pointer caveat (both families)
//!
//! A relocatable Rust `const` cannot hold a host address, so a pointer field
//! records the **target symbol name** and stores no address. Scalar fields are
//! exact; pointers are compared by symbol identity rather than by value.
//!
//! # Schema ownership
//!
//! The two families have separate `pub mod` roots on purpose. They are different
//! record shapes (`aFTR_PROFILE` profile/rig/vtable data versus packed scene
//! words and actor rows), so they are a union of disjoint modules rather than two
//! models of one table.

pub mod furniture_part3;

#[rustfmt::skip]
#[path = "scene_generated.rs"]
pub mod scene;

pub use furniture_part3::{FURNITURE_PROFILES, FurnitureProfile, FurnitureSource, SOURCE_MANIFEST};

pub use scene::{ActorData, SceneWord, SceneWordKind};
