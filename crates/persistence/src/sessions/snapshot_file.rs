//! A snapshot as an evidence file (D65).

use std::collections::HashMap;
use std::time::SystemTime;

use crampet_device::{ElementNode, ElementRef, Snapshot, Traits};
use crampet_primitives::json::{self, Slashes};
use crampet_primitives::wire::iso8601;
use crampet_primitives::{Rect, Role, Size};
use serde::{Deserialize, Serialize};

/// A snapshot as an evidence file (D65): its trees flattened in preorder, one element per line,
/// each naming its parent, so a diff against another run's file shows the elements that changed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotFile {
    #[serde(rename = "appID")]
    app_id: String,
    generation: u64,
    screen: Size,
    #[serde(with = "iso8601")]
    taken_at: SystemTime,
    /// The app's tree: the first is its root.
    elements: Vec<Element>,
    /// Alerts, the keyboard: each element without a parent starts one.
    system: Vec<Element>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Element {
    r#ref: ElementRef,
    /// None at the top of a tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<ElementRef>,
    role: Role,
    native_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    placeholder: Option<String>,
    frame: Rect,
    /// None when only `enabled`, as most elements are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    traits: Option<Traits>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Header<'a> {
    #[serde(rename = "appID")]
    app_id: &'a str,
    generation: u64,
    screen: Size,
    #[serde(with = "iso8601")]
    taken_at: SystemTime,
}

impl SnapshotFile {
    /// The JSON with each element on its own line.
    pub(crate) fn data(snapshot: &Snapshot) -> Result<Vec<u8>, serde_json::Error> {
        let mut elements = Vec::new();
        flatten(&snapshot.root, None, &mut elements);
        let mut system = Vec::new();
        for tree in &snapshot.system {
            flatten(tree, None, &mut system);
        }
        let list = |elements: &[Element]| -> Result<Vec<u8>, serde_json::Error> {
            if elements.is_empty() {
                return Ok(b"[]".to_vec());
            }
            let mut out = b"[\n".to_vec();
            for (index, element) in elements.iter().enumerate() {
                if index > 0 {
                    out.extend_from_slice(b",\n");
                }
                out.extend(json::to_string(element, Slashes::Plain)?.into_bytes());
            }
            out.extend_from_slice(b"\n]");
            Ok(out)
        };
        // The header's closing brace is dropped: the element lists go before it.
        let mut out = json::to_string(
            &Header {
                app_id: &snapshot.app_id,
                generation: snapshot.generation,
                screen: snapshot.screen,
                taken_at: snapshot.taken_at,
            },
            Slashes::Plain,
        )?
        .into_bytes();
        out.pop();
        out.extend_from_slice(br#","elements":"#);
        out.extend(list(&elements)?);
        out.extend_from_slice(br#","system":"#);
        out.extend(list(&system)?);
        out.extend_from_slice(b"}\n");
        Ok(out)
    }

    /// The snapshot, its trees rebuilt from the parents.
    pub(crate) fn snapshot(self) -> Result<Snapshot, String> {
        let mut roots = trees(self.elements);
        if roots.len() != 1 {
            return Err(format!("{} app trees instead of one", roots.len()));
        }
        Ok(Snapshot {
            generation: self.generation,
            app_id: self.app_id,
            root: roots.remove(0),
            system: trees(self.system),
            screen: self.screen,
            taken_at: self.taken_at,
        })
    }
}

/// `node` and its descendants in preorder.
fn flatten(node: &ElementNode, parent: Option<&ElementRef>, out: &mut Vec<Element>) {
    out.push(Element {
        r#ref: node.r#ref.clone(),
        parent: parent.cloned(),
        role: node.role,
        native_type: node.native_type.clone(),
        identifier: node.identifier.clone(),
        label: node.label.clone(),
        text: node.text.clone(),
        value: node.value.clone(),
        placeholder: node.placeholder.clone(),
        frame: node.frame,
        traits: (node.traits != Traits::ENABLED).then_some(node.traits),
    });
    for child in &node.children {
        flatten(child, Some(&node.r#ref), out);
    }
}

/// The trees these make, in order: an element whose parent isn't here is dropped.
fn trees(elements: Vec<Element>) -> Vec<ElementNode> {
    fn node(
        element: Element,
        children: &mut HashMap<Option<ElementRef>, Vec<Element>>,
    ) -> ElementNode {
        let own = children
            .remove(&Some(element.r#ref.clone()))
            .unwrap_or_default();
        ElementNode {
            children: own.into_iter().map(|child| node(child, children)).collect(),
            r#ref: element.r#ref,
            role: element.role,
            native_type: element.native_type,
            identifier: element.identifier,
            label: element.label,
            text: element.text,
            value: element.value,
            placeholder: element.placeholder,
            frame: element.frame,
            traits: element.traits.unwrap_or(Traits::ENABLED),
        }
    }
    let mut children: HashMap<Option<ElementRef>, Vec<Element>> = HashMap::new();
    for element in elements {
        children
            .entry(element.parent.clone())
            .or_default()
            .push(element);
    }
    let roots = children.remove(&None).unwrap_or_default();
    roots
        .into_iter()
        .map(|root| node(root, &mut children))
        .collect()
}
