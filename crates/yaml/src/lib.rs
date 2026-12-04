//! Strict reading and canonical writing of the flow file and `crampet.yaml` (D17), with errors
//! located by file, line and column. The only crate that uses the YAML parser (ADR-0013,
//! ADR-0018: `saphyr-parser`, spike #270 in docs/spikes/07-yaml.md).
//!
//! Ported from `packages/core/Sources/YAML` (#274). Swift's `Decodable` over Yams becomes
//! [`FromYaml`] over a [`Cursor`]: a type reads its own part, refusing unknown keys and wrong
//! kinds, and [`Format`] composes the file, reads it and locates any error in it.

mod compose;
mod decode;
mod format;
mod node;
mod read_error;
mod scalar;
mod value;
mod writer;

pub use decode::{Cursor, FromYaml, KeywordReading, LaterKeys, Mapping};
pub use format::{Document, Format, NamedItems};
pub use node::{Mark, Node, NodeKind, ScalarStyle, Tag};
pub use read_error::{PathComponent, ReadError};
pub use value::Value;
pub use writer::Writer;
