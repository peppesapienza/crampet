//! Reading a Crampet YAML file strictly (D17): unknown keys, booleans other than `true`/`false`
//! and unknown keywords are `ReadError`s, located by `Format::decode`. Swift's `Decoder` and
//! keyed container become `Cursor` and `Mapping`; their messages and locations are the same.

use std::collections::{BTreeMap, HashMap};

use crampet_primitives::{CrampetError, FlowId, Keyword, Point, ProjectId};

use crate::node::{Node, NodeKind, Tag};
use crate::read_error::{PathComponent, ReadError};

/// A type a Crampet YAML file spells: Swift's `Decodable`, over a `Cursor`.
pub trait FromYaml: Sized {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError>;
}

/// Keys a format has but this Crampet doesn't read yet, and why: they're refused as not
/// supported yet, with `hint`, rather than as unknown.
#[derive(Debug, Clone, Copy)]
pub struct LaterKeys {
    keys: &'static [&'static str],
    hint: &'static str,
}

impl LaterKeys {
    pub const NONE: LaterKeys = LaterKeys {
        keys: &[],
        hint: "",
    };

    pub const fn new(keys: &'static [&'static str], hint: &'static str) -> Self {
        Self { keys, hint }
    }
}

/// A value in the file and where it is: what a `FromYaml` type reads.
#[derive(Debug, Clone)]
pub struct Cursor<'a> {
    node: &'a Node,
    path: Vec<PathComponent>,
}

/// A mapping in the file, with `<<` merge keys applied as Yams applies them.
#[derive(Debug, Clone)]
pub struct Mapping<'a> {
    path: Vec<PathComponent>,
    pairs: Vec<(&'a Node, &'a Node)>,
}

impl<'a> Cursor<'a> {
    pub(crate) fn root(node: &'a Node) -> Self {
        Self {
            node,
            path: Vec::new(),
        }
    }

    fn child(&self, node: &'a Node, component: PathComponent) -> Self {
        let mut path = self.path.clone();
        path.push(component);
        Self { node, path }
    }

    pub fn node(&self) -> &'a Node {
        self.node
    }

    pub fn path(&self) -> &[PathComponent] {
        &self.path
    }

    /// A plain null (`~`, `null` or nothing): what an optional value reads as absent.
    pub fn is_null(&self) -> bool {
        self.node.is_null()
    }

    /// An error at this value.
    pub fn error(&self, message: impl Into<String>) -> ReadError {
        ReadError::new(&self.path, message)
    }

    /// The mapping, keys unchecked.
    pub fn mapping(&self) -> Result<Mapping<'a>, ReadError> {
        match &self.node.kind {
            NodeKind::Mapping { pairs, .. } => Ok(Mapping {
                path: self.path.clone(),
                pairs: flatten(pairs),
            }),
            _ => Err(ReadError::expected(&self.path, "a mapping")),
        }
    }

    /// The mapping, with no keys but `keys`; a clearer error for keys the format has but this
    /// Crampet doesn't read yet (`later`). `what` names it in errors: "a step".
    pub fn strict_mapping(
        &self,
        keys: &[&str],
        what: &str,
        later: &LaterKeys,
    ) -> Result<Mapping<'a>, ReadError> {
        self.refuse_keys(keys, what, later)?;
        self.mapping()
    }

    /// Checks that the value is a mapping with no keys but `keys`.
    pub fn refuse_keys(
        &self,
        keys: &[&str],
        what: &str,
        later: &LaterKeys,
    ) -> Result<(), ReadError> {
        let mapping = self
            .mapping()
            .map_err(|_| ReadError::expected(&self.path, format!("a mapping for {what}")))?;
        for key in mapping.keys() {
            if keys.contains(&key) {
                continue;
            }
            let mut path = self.path.clone();
            path.push(PathComponent::key(key));
            if later.keys.contains(&key) {
                return Err(
                    ReadError::new(&path, format!("`{key}` isn't supported yet"))
                        .with_hint(later.hint)
                        .about_key(),
                );
            }
            let expected = if keys.is_empty() {
                "no keys".to_owned()
            } else {
                format!("`{}`", keys.join("`, `"))
            };
            return Err(
                ReadError::new(&path, format!("Unknown key `{key}` in {what}"))
                    .with_hint(format!("Expected {expected}"))
                    .about_key(),
            );
        }
        Ok(())
    }

    /// The list's items.
    pub fn list(&self) -> Result<Vec<Cursor<'a>>, ReadError> {
        match &self.node.kind {
            NodeKind::Sequence { items, .. } => Ok(items
                .iter()
                .enumerate()
                .map(|(index, item)| self.child(item, PathComponent::index(index)))
                .collect()),
            _ => Err(ReadError::expected(&self.path, "a list")),
        }
    }

    pub fn decode<T: FromYaml>(&self) -> Result<T, ReadError> {
        T::from_yaml(self)
    }

    /// A keyword such as a role or a mode; anything else is an error listing the valid ones.
    /// `what` names it with its article: "a role".
    pub fn keyword<K: Keyword>(&self, what: &str) -> Result<K, ReadError> {
        K::read_keyword(&self.decode::<String>()?, what, &self.path, false)
    }

    /// Runs `body`, placing a `CrampetError` it returns (a broken invariant) at this value.
    pub fn checking<T>(
        &self,
        body: impl FnOnce() -> Result<T, CrampetError>,
    ) -> Result<T, ReadError> {
        body().map_err(|error| ReadError::locating(error, &self.path))
    }

    fn scalar(&self) -> Result<&'a Node, ReadError> {
        match self.node.kind {
            NodeKind::Scalar { .. } => Ok(self.node),
            // Yams asks for a scalar before constructing any scalar type.
            _ => Err(ReadError::expected(&self.path, "text")),
        }
    }
}

/// Yams' `Mapping.flatten`: a `<<` key's mapping (or list of mappings) is merged in ahead of
/// the other keys, so on lookup the mapping's own keys win.
fn flatten(pairs: &[(Node, Node)]) -> Vec<(&Node, &Node)> {
    let mut merged = Vec::new();
    let mut own = Vec::new();
    for (key, value) in pairs {
        if key.tag() != Tag::Merge {
            own.push((key, value));
            continue;
        }
        match &value.kind {
            NodeKind::Mapping { pairs, .. } => merged.extend(flatten(pairs)),
            NodeKind::Sequence { items, .. } => {
                for item in items.iter().rev() {
                    if let NodeKind::Mapping { pairs, .. } = &item.kind {
                        merged.extend(flatten(pairs));
                    }
                }
            }
            NodeKind::Scalar { .. } => {}
        }
    }
    merged.extend(own);
    merged
}

impl<'a> Mapping<'a> {
    pub fn path(&self) -> &[PathComponent] {
        &self.path
    }

    /// Every key, in the file's order (merged keys first).
    pub fn keys(&self) -> Vec<&'a str> {
        self.pairs
            .iter()
            .filter_map(|(key, _)| key.string())
            .collect()
    }

    pub fn contains(&self, key: &str) -> bool {
        self.pairs.iter().any(|(k, _)| k.is_key(key))
    }

    /// The value of `key`, if the mapping has it (the last one, as Yams looks it up).
    pub fn get(&self, key: &str) -> Option<Cursor<'a>> {
        let (_, value) = self.pairs.iter().rev().find(|(k, _)| k.is_key(key))?;
        Some(Cursor {
            node: value,
            path: self.path_to(key),
        })
    }

    /// The value of `key`, which must be there: `` `key` is missing `` at the mapping otherwise.
    pub fn field(&self, key: &str) -> Result<Cursor<'a>, ReadError> {
        self.get(key)
            .ok_or_else(|| ReadError::new(&self.path, format!("`{key}` is missing")))
    }

    pub fn decode<T: FromYaml>(&self, key: &str) -> Result<T, ReadError> {
        self.field(key)?.decode()
    }

    /// `None` when the key is missing or null (Swift's `decodeIfPresent`).
    pub fn decode_optional<T: FromYaml>(&self, key: &str) -> Result<Option<T>, ReadError> {
        match self.get(key) {
            Some(value) if !value.is_null() => value.decode().map(Some),
            _ => Ok(None),
        }
    }

    /// `true` or `false`; YAML 1.1's other booleans (`yes`, `on`…) are errors (D17).
    pub fn flag(&self, key: &str) -> Result<Option<bool>, ReadError> {
        match self.decode_optional::<String>(key)?.as_deref() {
            None => Ok(None),
            Some("true") => Ok(Some(true)),
            Some("false") => Ok(Some(false)),
            Some(other) => Err(ReadError::new(
                &self.path_to(key),
                format!("Expected `true` or `false`, found `{other}`"),
            )),
        }
    }

    /// A keyword such as a role or a mode; anything else is an error listing the valid ones.
    /// `what` names it with its article: "a role".
    pub fn keyword<K: Keyword>(&self, key: &str, what: &str) -> Result<K, ReadError> {
        K::read_keyword(
            &self.decode::<String>(key)?,
            what,
            &self.path_to(key),
            false,
        )
    }

    pub fn keyword_optional<K: Keyword>(
        &self,
        key: &str,
        what: &str,
    ) -> Result<Option<K>, ReadError> {
        if self.contains(key) {
            self.keyword(key, what).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Runs `body`, placing a `CrampetError` it returns at the value of `key`.
    pub fn checking<T>(
        &self,
        key: &str,
        body: impl FnOnce() -> Result<T, CrampetError>,
    ) -> Result<T, ReadError> {
        body().map_err(|error| ReadError::locating(error, &self.path_to(key)))
    }

    /// The path to the value of `key`.
    pub fn path_to(&self, key: &str) -> Vec<PathComponent> {
        let mut path = self.path.clone();
        path.push(PathComponent::key(key));
        path
    }
}

/// Reading a `Keyword` strictly: Swift's `init(keyword:_:at:isKey:)`.
pub trait KeywordReading: Keyword {
    /// The keyword `word`, else an error at `path` listing the valid ones; `is_key` when the word
    /// is a mapping's key (an agent role), so the error points at the key.
    fn read_keyword(
        word: &str,
        what: &str,
        path: &[PathComponent],
        is_key: bool,
    ) -> Result<Self, ReadError> {
        Self::from_keyword(word).ok_or_else(|| {
            let words: Vec<&str> = Self::ALL.iter().map(|case| case.as_str()).collect();
            let error = ReadError::new(path, format!("`{word}` isn't {what}"))
                .with_hint(format!("Use one of: {}", words.join(", ")));
            if is_key { error.about_key() } else { error }
        })
    }
}

impl<K: Keyword> KeywordReading for K {}

impl FromYaml for String {
    /// Any scalar's text, as Yams' `String.construct`: `500` and `true` are text too.
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        Ok(cursor.scalar()?.string().unwrap_or_default().to_owned())
    }
}

macro_rules! whole_numbers {
    ($($type:ty),+) => {$(
        impl FromYaml for $type {
            fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
                cursor
                    .scalar()?
                    .int()
                    .and_then(|int| <$type>::try_from(int).ok())
                    .ok_or_else(|| ReadError::expected(&cursor.path, "a whole number"))
            }
        }
    )+};
}

whole_numbers!(i64, i32, u32, u64, usize);

impl FromYaml for f64 {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor
            .scalar()?
            .double()
            .ok_or_else(|| ReadError::expected(&cursor.path, "a number"))
    }
}

impl FromYaml for bool {
    /// Yams' `Bool.construct` (`yes` is true); Crampet's files read flags with `Mapping::flag`.
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor
            .scalar()?
            .bool()
            .ok_or_else(|| ReadError::expected(&cursor.path, "Bool"))
    }
}

impl<T: FromYaml> FromYaml for Option<T> {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        if cursor.is_null() {
            Ok(None)
        } else {
            cursor.decode().map(Some)
        }
    }
}

impl<T: FromYaml> FromYaml for Vec<T> {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor.list()?.iter().map(Cursor::decode).collect()
    }
}

fn entries<'a, T: FromYaml>(
    cursor: &Cursor<'a>,
) -> Result<impl Iterator<Item = Result<(String, T), ReadError>> + 'a, ReadError> {
    let mapping = cursor.mapping()?;
    let keys = mapping.keys();
    Ok(keys
        .into_iter()
        .map(move |key| Ok((key.to_owned(), mapping.decode(key)?))))
}

impl<T: FromYaml> FromYaml for BTreeMap<String, T> {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        entries(cursor)?.collect()
    }
}

impl<T: FromYaml, S: std::hash::BuildHasher + Default> FromYaml for HashMap<String, T, S> {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        entries(cursor)?.collect()
    }
}

impl FromYaml for FlowId {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor.decode().map(FlowId)
    }
}

impl FromYaml for ProjectId {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor.decode().map(ProjectId)
    }
}

impl FromYaml for Point {
    /// Swift's synthesized `Decodable`: `x` and `y`, other keys ignored (the selector refuses
    /// them first).
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.mapping()?;
        Ok(Point::new(fields.decode("x")?, fields.decode("y")?))
    }
}
