use crampet_primitives::SecretRedaction;

use crate::{ElementNode, Snapshot};

impl Snapshot {
    /// With the value of each of `secrets` (by name) shown as `${secrets.NAME}` wherever it
    /// appears: a field shows what was typed into it unless the app masks it, so a snapshot taken
    /// after a secret was typed can't leave the process as it is (boundary 7).
    #[must_use]
    pub fn redacting_secrets<K: AsRef<str>, V: AsRef<str>>(
        &self,
        secrets: impl IntoIterator<Item = (K, V)>,
    ) -> Snapshot {
        let redaction = SecretRedaction::new(secrets);
        if redaction.is_empty() {
            return self.clone();
        }
        let redact = |string: &str| redaction.redacting(string);
        Snapshot {
            root: self.root.mapping_strings(&redact),
            system: self
                .system
                .iter()
                .map(|surface| surface.mapping_strings(&redact))
                .collect(),
            ..self.clone()
        }
    }

    /// The names of `secrets` whose values appear in it, where `redacting_secrets` would replace
    /// them, sorted.
    pub fn secrets_shown<K: AsRef<str>, V: AsRef<str>>(
        &self,
        secrets: impl IntoIterator<Item = (K, V)>,
    ) -> Vec<String> {
        let mut names: Vec<String> = secrets
            .into_iter()
            .filter(|(_, value)| !value.as_ref().is_empty() && self.contains(value.as_ref()))
            .map(|(name, _)| name.as_ref().to_owned())
            .collect();
        names.sort();
        names
    }

    fn contains(&self, text: &str) -> bool {
        let predicate = |string: &str| string.contains(text);
        self.root.contains_string(&predicate)
            || self
                .system
                .iter()
                .any(|surface| surface.contains_string(&predicate))
    }
}

impl ElementNode {
    /// This node and its descendants with every string attribute passed through `transform`.
    fn mapping_strings(&self, transform: &dyn Fn(&str) -> String) -> ElementNode {
        let map = |string: &Option<String>| string.as_deref().map(transform);
        ElementNode {
            r#ref: self.r#ref.clone(),
            role: self.role,
            native_type: self.native_type.clone(),
            identifier: map(&self.identifier),
            label: map(&self.label),
            text: map(&self.text),
            value: map(&self.value),
            placeholder: map(&self.placeholder),
            frame: self.frame,
            traits: self.traits,
            children: self
                .children
                .iter()
                .map(|child| child.mapping_strings(transform))
                .collect(),
        }
    }

    /// Whether a string attribute of this node or a descendant (those `mapping_strings` maps)
    /// satisfies `predicate`, stopping at the first.
    fn contains_string(&self, predicate: &dyn Fn(&str) -> bool) -> bool {
        [
            &self.identifier,
            &self.label,
            &self.text,
            &self.value,
            &self.placeholder,
        ]
        .into_iter()
        .any(|string| string.as_deref().is_some_and(predicate))
            || self
                .children
                .iter()
                .any(|child| child.contains_string(predicate))
    }
}
