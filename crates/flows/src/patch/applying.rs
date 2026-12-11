//! Applying a patch to a flow: RFC 6902 over the flow file's data, then a strict read.

use crampet_primitives::CrampetError;
use crampet_yaml::Value;

use super::{FlowPatch, Operation, Pointer};
use crate::flow::{Flow, flow_invalid};
use crate::format::FILE;
use crate::step::StepId;

impl FlowPatch {
    /// `flow` with the operations applied in order, all or none (RFC 6902), then read as strictly
    /// as a flow file, so a patch can't make a flow that wouldn't read. `FLOW_INVALID` naming the
    /// operation that doesn't apply (`Patch operation 2 (remove /steps/{id=s9}): No step has the
    /// id s9`), or locating by pointer what makes the result an invalid flow (`patched flow at
    /// /steps/{id=s4}/tapOn/selector: …`).
    pub fn applied(&self, flow: &Flow) -> Result<Flow, CrampetError> {
        let mut document = FILE.value(&flow.yaml(), None)?;
        for (offset, operation) in self.operations.iter().enumerate() {
            if let Err(error) = apply(&mut document, operation) {
                let invalid = flow_invalid(format!(
                    "Patch operation {} ({operation}): {}",
                    offset + 1,
                    error.message
                ));
                return Err(match error.hint {
                    Some(hint) => invalid.with_hint(hint),
                    None => invalid,
                });
            }
        }
        FILE.decode_value(&document, Some("patched flow"))
    }
}

/// Why an operation doesn't apply, before `applied` names the operation.
struct PatchError {
    message: String,
    hint: Option<&'static str>,
}

impl PatchError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hint: None,
        }
    }
}

type Applied<T> = Result<T, PatchError>;

fn pointer(tokens: &[String]) -> Pointer {
    Pointer::from_tokens(tokens.to_vec())
}

fn apply(document: &mut Value, operation: &Operation) -> Applied<()> {
    match operation {
        Operation::Add(path, value) => add(document, value.clone(), path),
        Operation::Remove(path) => remove(document, path).map(|_| ()),
        Operation::Replace(path, value) => {
            if path.tokens.is_empty() {
                *document = value.clone();
                return Ok(());
            }
            edit(document, path, |parent, token, walked| {
                replace(parent, token, value.clone(), walked)
            })
        }
        Operation::Move { from, to } => {
            if from == to {
                return value_at(document, from).map(|_| ());
            }
            if to.tokens.starts_with(&from.tokens) {
                return Err(PatchError::new(format!(
                    "`{to}` is inside `{from}`, so it can't be moved there"
                )));
            }
            let moved = remove(document, from)?;
            add(document, moved, to)
        }
        Operation::Copy { from, to } => {
            let copied = value_at(document, from)?;
            add(document, copied, to)
        }
        Operation::Test(path, expected) => {
            let actual = value_at(document, path)?;
            if is_equal(&actual, expected) {
                Ok(())
            } else {
                Err(PatchError::new(format!(
                    "`{path}` is {actual}, not {expected}"
                )))
            }
        }
    }
}

/// RFC 6902 `add`: an empty `path` replaces the whole flow.
fn add(document: &mut Value, value: Value, path: &Pointer) -> Applied<()> {
    if path.tokens.is_empty() {
        *document = value;
        return Ok(());
    }
    edit(document, path, |parent, token, walked| {
        add_child(parent, value, token, walked)
    })
}

fn remove(document: &mut Value, path: &Pointer) -> Applied<Value> {
    edit(document, path, remove_child)
}

// Walking a pointer

fn value_at(document: &Value, path: &Pointer) -> Applied<Value> {
    let mut value = document;
    let mut walked: Vec<String> = Vec::new();
    for token in &path.tokens {
        value = child(value, token, &walked)?;
        walked.push(token.clone());
    }
    Ok(value.clone())
}

/// Runs `body` on the list or mapping that holds the value `path` names, with that value's token
/// and the tokens on the way to it.
fn edit<T>(
    document: &mut Value,
    path: &Pointer,
    body: impl FnOnce(&mut Value, &str, &[String]) -> Applied<T>,
) -> Applied<T> {
    let Some((last, parents)) = path.tokens.split_last() else {
        return Err(PatchError::new("The whole flow can't be removed"));
    };
    let mut parent = document;
    let mut walked: Vec<String> = Vec::new();
    for token in parents {
        walked.push(token.clone());
        parent = match parent {
            Value::Mapping(mapping) => mapping
                .get_mut(token)
                .ok_or_else(|| PatchError::new(format!("`{}` doesn't exist", pointer(&walked))))?,
            Value::List(items) => {
                let index = index_of(token, items, &walked[..walked.len() - 1], false)?;
                &mut items[index]
            }
            other => {
                return Err(PatchError::new(format!(
                    "`{}` has no `{token}`: it's {other}",
                    pointer(&walked[..walked.len() - 1])
                )));
            }
        };
    }
    body(parent, last, &walked)
}

// Editing a list or mapping

/// The value `token` names in this list or mapping, which is at `walked`.
fn child<'a>(parent: &'a Value, token: &str, walked: &[String]) -> Applied<&'a Value> {
    match parent {
        Value::Mapping(mapping) => mapping.get(token).ok_or_else(|| {
            let mut path = walked.to_vec();
            path.push(token.to_owned());
            PatchError::new(format!("`{}` doesn't exist", pointer(&path)))
        }),
        Value::List(items) => Ok(&items[index_of(token, items, walked, false)?]),
        other => Err(PatchError::new(format!(
            "`{}` has no `{token}`: it's {other}",
            pointer(walked)
        ))),
    }
}

fn add_child(parent: &mut Value, value: Value, token: &str, walked: &[String]) -> Applied<()> {
    match parent {
        Value::Mapping(mapping) => {
            mapping.insert(token.to_owned(), value);
            Ok(())
        }
        Value::List(items) => {
            let index = index_of(token, items, walked, true)?;
            items.insert(index, value);
            Ok(())
        }
        other => Err(PatchError::new(format!(
            "`{}` has no `{token}`: it's {other}",
            pointer(walked)
        ))),
    }
}

fn replace(parent: &mut Value, token: &str, value: Value, walked: &[String]) -> Applied<()> {
    child(parent, token, walked)?;
    match parent {
        Value::Mapping(mapping) => {
            mapping.insert(token.to_owned(), value);
        }
        Value::List(items) => {
            let index = index_of(token, items, walked, false)?;
            items[index] = value;
        }
        _ => {}
    }
    Ok(())
}

fn remove_child(parent: &mut Value, token: &str, walked: &[String]) -> Applied<Value> {
    let removed = child(parent, token, walked)?.clone();
    match parent {
        Value::Mapping(mapping) => {
            mapping.remove(token);
        }
        Value::List(items) => {
            let index = index_of(token, items, walked, false)?;
            items.remove(index);
        }
        _ => {}
    }
    Ok(removed)
}

/// The index `token` names in `items`, the list at `walked`: `{id=…}` names the step with that
/// id, `-` the end (only to put a value there), a number a position, except in `steps`.
fn index_of(token: &str, items: &[Value], walked: &[String], inserting: bool) -> Applied<usize> {
    let list = pointer(walked);
    if let Some(id) = Pointer::step_id_of(token) {
        return items
            .iter()
            .position(|item| step_id(item).as_ref() == Some(&id))
            .ok_or_else(|| PatchError::new(format!("No step has the id {id}")));
    }
    if token == "-" {
        if !inserting {
            return Err(PatchError::new(format!(
                "`{list}/-` is past the end: only `add`, `move` and `copy` go there"
            )));
        }
        return Ok(items.len());
    }
    if walked == ["steps"] {
        return Err(PatchError {
            message: "Steps are addressed by id, not by position: `/steps/{id=…}`".to_owned(),
            hint: Some("To add a step at the end, use `/steps/-`"),
        });
    }
    // RFC 6901: digits only, no leading zeros.
    token
        .parse::<usize>()
        .ok()
        .filter(|index| {
            index.to_string() == token
                && (*index < items.len() || (inserting && *index == items.len()))
        })
        .ok_or_else(|| PatchError::new(format!("`{list}` has no item `{token}`")))
}

/// The `id` of a step, when this is one.
fn step_id(value: &Value) -> Option<StepId> {
    let Value::Mapping(mapping) = value else {
        return None;
    };
    match mapping.get("id")? {
        Value::String(id) => Some(StepId(id.clone())),
        Value::Int(id) => Some(StepId(id.to_string())),
        _ => None,
    }
}

/// RFC 6902 equality: numbers compare by value, so `1` is `1.0`.
#[expect(
    clippy::cast_precision_loss,
    clippy::float_cmp,
    reason = "a YAML integer equals the same double, as RFC 6902 compares numbers"
)]
fn is_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Int(int), Value::Double(double)) | (Value::Double(double), Value::Int(int)) => {
            *int as f64 == *double
        }
        (Value::List(left), Value::List(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(l, r)| is_equal(l, r))
        }
        (Value::Mapping(left), Value::Mapping(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, value)| right.get(key).is_some_and(|other| is_equal(value, other)))
        }
        _ => left == right,
    }
}
