//! How an env var's name is matched, which differs by OS (D78).

use std::collections::BTreeMap;

/// Windows ignores the case of an env var's name; the other OSes don't. Only the process
/// environment is matched this way: a dotenv file's names are exact everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnvNames {
    Exact,
    IgnoringCase,
}

impl Default for EnvNames {
    fn default() -> Self {
        Self::HOST
    }
}

impl EnvNames {
    pub(crate) const HOST: Self = if cfg!(windows) {
        Self::IgnoringCase
    } else {
        Self::Exact
    };

    /// Whether `lhs` and `rhs` name the same env var. ASCII is enough: a `${vars.NAME}` or
    /// `${secrets.NAME}` has no other letters.
    pub(crate) fn same(self, lhs: &str, rhs: &str) -> bool {
        match self {
            Self::Exact => lhs == rhs,
            Self::IgnoringCase => lhs.eq_ignore_ascii_case(rhs),
        }
    }

    /// `name`'s value in `variables`: under that spelling if there is one, else any the OS takes
    /// for it.
    pub(crate) fn get<'a, V>(
        self,
        variables: &'a BTreeMap<String, V>,
        name: &str,
    ) -> Option<&'a V> {
        variables.get(name).or_else(|| {
            variables
                .iter()
                .find(|(key, _)| self.same(key, name))
                .map(|(_, value)| value)
        })
    }

    /// What follows `prefix` in `name`; `None` when it doesn't start with it.
    pub(crate) fn strip_prefix<'a>(self, name: &'a str, prefix: &str) -> Option<&'a str> {
        let (start, rest) = name.split_at_checked(prefix.len())?;
        self.same(start, prefix).then_some(rest)
    }
}

// Both ways of matching run on every OS; `tests/secrets.rs` checks the host's.
#[cfg(test)]
mod tests {
    use crampet_projects::config::Environment;

    use super::*;
    use crate::{EnvSecretProvider, EnvironmentFile, ProjectSecrets, ProjectVariables, Source};
    use crampet_primitives::SECRET_PREFIX;

    #[test]
    fn a_name_folds_case_only_when_told_to() {
        for (name, names, lhs, rhs, expected) in [
            (
                "ignoring",
                EnvNames::IgnoringCase,
                "SECRET_Pin",
                "secret_PIN",
                true,
            ),
            ("exact", EnvNames::Exact, "SECRET_Pin", "secret_PIN", false),
            ("same", EnvNames::Exact, "SECRET_PIN", "SECRET_PIN", true),
            (
                "longer",
                EnvNames::IgnoringCase,
                "SECRET_PIN",
                "SECRET_PINS",
                false,
            ),
        ] {
            // When / Then the two names are compared
            assert_eq!(names.same(lhs, rhs), expected, "{name}");
        }
    }

    #[test]
    fn a_prefix_is_stripped_by_the_same_rule() {
        for (name, names, variable, expected) in [
            (
                "ignoring",
                EnvNames::IgnoringCase,
                "Secret_pin",
                Some("pin"),
            ),
            ("exact", EnvNames::Exact, "Secret_pin", None),
            // A char boundary falls inside the prefix's length.
            ("not ASCII", EnvNames::IgnoringCase, "SECRÉ", None),
        ] {
            // When / Then the prefix is stripped, or it isn't there
            let rest = names.strip_prefix(variable, SECRET_PREFIX);
            assert_eq!(rest, expected, "{name}");
        }
    }

    #[test]
    fn the_exact_spelling_wins() {
        // Given two spellings of one name
        let variables = BTreeMap::from([("PIN".to_owned(), 1), ("pin".to_owned(), 2)]);

        // When / Then each spelling gets its own, and another only when case is ignored
        assert_eq!(EnvNames::IgnoringCase.get(&variables, "pin"), Some(&2));
        assert_eq!(EnvNames::IgnoringCase.get(&variables, "PIN"), Some(&1));
        assert!(EnvNames::IgnoringCase.get(&variables, "Pin").is_some());
        assert_eq!(EnvNames::Exact.get(&variables, "Pin"), None);
    }

    #[test]
    fn a_secret_is_found_whatever_its_case_when_it_is_ignored() {
        // Given one env var, matched both ways
        let environment = [("Secret_Pin", "1234")];
        let ignoring = EnvSecretProvider::matching(EnvNames::IgnoringCase, environment);
        let exact = EnvSecretProvider::matching(EnvNames::Exact, environment);

        // When / Then only ignoring case finds it
        assert_eq!(ignoring.value("PIN"), Some("1234"));
        assert_eq!(ignoring.value("pin"), Some("1234"));
        assert_eq!(exact.value("Pin"), None);
        assert_eq!(exact.names(), Vec::<String>::new());
    }

    #[test]
    fn a_declared_secret_is_listed_once_under_its_declared_name() {
        // Given a declared `pin` set as `SECRET_PIN`
        let secrets = ProjectSecrets::new(
            EnvSecretProvider::matching(EnvNames::IgnoringCase, [("SECRET_PIN", "1234")]),
            Some(file(&[], &["pin"])),
        );

        // When / Then it's one secret, under the declared name
        assert_eq!(
            secrets.sources().unwrap(),
            BTreeMap::from([("pin".to_owned(), vec![Source::Environment])])
        );
        // What a session's log redacts.
        assert_eq!(secrets.values().unwrap()["pin"].expose(), "1234");
    }

    #[test]
    fn a_variable_is_read_under_its_declared_name() {
        // Given a declared `API_HOST` set as `Api_Host`
        let environment = [("Api_Host", "staging.example.com"), ("OTHER", "x")];
        let declared = file(&["API_HOST"], &[]);
        let ignoring =
            ProjectVariables::matching(EnvNames::IgnoringCase, declared.clone(), environment);
        let exact = ProjectVariables::matching(EnvNames::Exact, declared, environment);

        // When / Then only ignoring case reads it, as declared
        assert_eq!(
            ignoring.values().unwrap(),
            BTreeMap::from([("API_HOST".to_owned(), "staging.example.com".to_owned())])
        );
        assert_eq!(exact.values().unwrap(), BTreeMap::new());
    }

    /// An environment declaring `vars` and `secrets`, with no file on disk.
    fn file(vars: &[&str], secrets: &[&str]) -> EnvironmentFile {
        let strings = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        let declaration = Environment::new(strings(vars), strings(secrets)).unwrap();
        EnvironmentFile::new(
            std::path::Path::new("no-such-project/.crampet"),
            "staging",
            declaration,
        )
    }
}
