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
    use crate::environment_file::SECRET_PREFIX;
    use crate::{EnvSecretProvider, EnvironmentFile, ProjectSecrets, ProjectVariables, Source};

    #[test]
    fn folds_case_only_when_told_to() {
        assert!(EnvNames::IgnoringCase.same("SECRET_Pin", "secret_PIN"));
        assert!(!EnvNames::Exact.same("SECRET_Pin", "secret_PIN"));
        assert!(EnvNames::Exact.same("SECRET_PIN", "SECRET_PIN"));
        assert!(!EnvNames::IgnoringCase.same("SECRET_PIN", "SECRET_PINS"));
        assert_eq!(
            EnvNames::IgnoringCase.strip_prefix("Secret_pin", SECRET_PREFIX),
            Some("pin")
        );
        assert_eq!(
            EnvNames::Exact.strip_prefix("Secret_pin", SECRET_PREFIX),
            None
        );
        assert_eq!(
            EnvNames::IgnoringCase.strip_prefix("SECRÉ", SECRET_PREFIX),
            None
        );
    }

    #[test]
    fn the_exact_spelling_wins() {
        let variables = BTreeMap::from([("PIN".to_owned(), 1), ("pin".to_owned(), 2)]);
        assert_eq!(EnvNames::IgnoringCase.get(&variables, "pin"), Some(&2));
        assert_eq!(EnvNames::IgnoringCase.get(&variables, "PIN"), Some(&1));
        assert!(EnvNames::IgnoringCase.get(&variables, "Pin").is_some());
        assert_eq!(EnvNames::Exact.get(&variables, "Pin"), None);
    }

    #[test]
    fn a_secret_is_found_whatever_its_case_when_it_is_ignored() {
        let environment = [("Secret_Pin", "1234")];
        let ignoring = EnvSecretProvider::matching(EnvNames::IgnoringCase, environment);
        assert_eq!(ignoring.value("PIN"), Some("1234"));
        assert_eq!(ignoring.value("pin"), Some("1234"));
        let exact = EnvSecretProvider::matching(EnvNames::Exact, environment);
        assert_eq!(exact.value("Pin"), None);
        assert_eq!(exact.names(), Vec::<String>::new());
    }

    #[test]
    fn a_declared_secret_is_listed_once_under_its_declared_name() {
        let secrets = ProjectSecrets::new(
            EnvSecretProvider::matching(EnvNames::IgnoringCase, [("SECRET_PIN", "1234")]),
            Some(file(&[], &["pin"])),
        );
        assert_eq!(
            secrets.sources().unwrap(),
            BTreeMap::from([("pin".to_owned(), vec![Source::Environment])])
        );
        // What a session's log redacts.
        assert_eq!(secrets.values().unwrap()["pin"].expose(), "1234");
    }

    #[test]
    fn a_variable_is_read_under_its_declared_name() {
        let environment = [("Api_Host", "staging.example.com"), ("OTHER", "x")];
        let declared = file(&["API_HOST"], &[]);
        let ignoring =
            ProjectVariables::matching(EnvNames::IgnoringCase, declared.clone(), environment);
        assert_eq!(
            ignoring.values().unwrap(),
            BTreeMap::from([("API_HOST".to_owned(), "staging.example.com".to_owned())])
        );
        let exact = ProjectVariables::matching(EnvNames::Exact, declared, environment);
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
