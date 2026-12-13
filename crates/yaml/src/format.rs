//! One of Crampet's YAML files, read strictly (D17).

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

use crate::compose::compose;
use crate::decode::{Cursor, FromYaml};
use crate::node::Node;
use crate::read_error::{PathComponent, ReadError};
use crate::value::Value;

/// One of Crampet's YAML files (the flow file, `crampet.yaml`): how its reader names the file and
/// its errors. Reading is strict (D17): each type reads its own part through its `FromYaml`
/// implementation, refusing unknown keys and wrong kinds with `Cursor::strict_mapping` and
/// friends; this composes the file, reads it and locates any error in it.
#[derive(Debug, Clone, Copy)]
pub struct Format {
    /// The file's name in messages when there's no path: `flow`, `crampet.yaml`.
    pub(crate) name: &'static str,
    /// The code of every error reading the file returns.
    pub(crate) error_code: Code,
    pub(crate) named_items: Option<NamedItems>,
}

/// A list whose items errors name by one of their keys: a flow's `steps` by `id`, so an error
/// inside one reads `step s3: …`.
#[derive(Debug, Clone, Copy)]
pub struct NamedItems {
    pub(crate) list: &'static str,
    pub(crate) key: &'static str,
    pub(crate) noun: &'static str,
}

impl NamedItems {
    pub const fn new(list: &'static str, key: &'static str, noun: &'static str) -> Self {
        Self { list, key, noun }
    }
}

impl Format {
    pub const fn new(
        name: &'static str,
        error_code: Code,
        named_items: Option<NamedItems>,
    ) -> Self {
        Self {
            name,
            error_code,
            named_items,
        }
    }

    /// Reads a file of this format strictly: unknown keys, wrong kinds and broken invariants
    /// fail with `error_code`, located by file, line and column. `source` is the file's path,
    /// for messages.
    pub fn decode<T: FromYaml>(&self, yaml: &str, source: Option<&str>) -> Result<T, CrampetError> {
        self.read(yaml, source).map(|(value, _)| value)
    }

    /// `decode`, also returning the file, to locate problems found after reading.
    pub fn read<T: FromYaml>(
        &self,
        yaml: &str,
        source: Option<&str>,
    ) -> Result<(T, Document), CrampetError> {
        let root = self.compose(yaml, source)?;
        let value = self.decode_node(&root, source, false)?;
        let document = Document {
            root,
            format: *self,
            source: source.map(str::to_owned),
        };
        Ok((value, document))
    }

    /// A file of this format as plain data, to edit by path (a patch) and then read with
    /// `decode_value`. Its errors are located like reading errors.
    pub fn value(&self, yaml: &str, source: Option<&str>) -> Result<Value, CrampetError> {
        let root = self.compose(yaml, source)?;
        Value::from_node(&root, &[])
            .map_err(|error| error.located(Some(&root), self, source, false))
    }

    /// Reads `value` as strictly as a file. It has no lines, so errors are located by JSON
    /// Pointer, a named item by its key: `patched flow at /steps/{id=s4}/tapOn: …`.
    pub fn decode_value<T: FromYaml>(
        &self,
        value: &Value,
        source: Option<&str>,
    ) -> Result<T, CrampetError> {
        self.decode_node(&value.to_node(), source, true)
    }

    /// The file's node tree, with each scalar's style and each collection's flow or block form:
    /// for checks on a file's form, such as the canonical round-trip.
    pub fn node(&self, yaml: &str, source: Option<&str>) -> Result<Node, CrampetError> {
        self.compose(yaml, source)
    }

    fn compose(&self, yaml: &str, source: Option<&str>) -> Result<Node, CrampetError> {
        match compose(yaml) {
            Ok(Some(root)) => Ok(root),
            Ok(None) => Err(
                ReadError::new(&[], format!("The {} file is empty", self.name))
                    .located(None, self, source, false),
            ),
            Err(error) => Err(error.located(None, self, source, false)),
        }
    }

    fn decode_node<T: FromYaml>(
        &self,
        root: &Node,
        source: Option<&str>,
        by_pointer: bool,
    ) -> Result<T, CrampetError> {
        T::from_yaml(&Cursor::root(root))
            .map_err(|error| error.located(Some(root), self, source, by_pointer))
    }
}

/// A file a `Format` read, kept to locate problems found after reading it (a flow calling one
/// that doesn't exist).
#[derive(Debug, Clone)]
pub struct Document {
    root: Node,
    format: Format,
    source: Option<String>,
}

impl Document {
    /// An error at `path` in the file, located and coded as a reading error is.
    #[track_caller]
    pub fn error(
        &self,
        path: &[PathComponent],
        message: impl Into<String>,
        hint: Option<&str>,
    ) -> CrampetError {
        let error = ReadError::new(path, message);
        let error = match hint {
            Some(hint) => error.with_hint(hint),
            None => error,
        };
        error.located(
            Some(&self.root),
            &self.format,
            self.source.as_deref(),
            false,
        )
    }
}
