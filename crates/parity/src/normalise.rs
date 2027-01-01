//! `parity_normalise`: replaces what differs per machine or per run with a placeholder, so a diff
//! shows which kind of value moved (contracts/baseline/README.md lists them). The rules match
//! `lib.sh`'s Perl ones, which are ASCII: `\b` is an ASCII word boundary and `\d` an ASCII digit.
//!
//! On Windows (`windows`) it also reads the CLI's output in that OS's spelling first: CRLF line
//! ends, either separator and any drive-letter case in the replaced paths, `\` after a path
//! placeholder, and `crampet.exe` for the program's name.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::{NoExpand, Regex};

/// The rules that don't depend on the machine, in `lib.sh`'s order: after the paths, before the
/// device.
static VALUES: LazyLock<[(Regex, &str); 4]> = LazyLock::new(|| {
    let rule = |pattern: &str, placeholder| (Regex::new(pattern).expect("a rule"), placeholder);
    [
        rule(
            r"(?-u:\b)[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}(?-u:\b)",
            "<UUID>",
        ),
        rule(
            r"(?-u:\b)[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]+)?(?:Z|[+-][0-9]{2}:?[0-9]{2})?",
            "<TIME>",
        ),
        rule(
            r"(?-u:\b)(?:[0-9]+ min )?[0-9]+(?:\.[0-9]+)? s(?-u:\b)",
            "<DUR>",
        ),
        rule(r"(?-u:\b)[0-9]+ ms(?-u:\b)", "<DUR>"),
    ]
});

static BUILD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)app [0-9a-f]{12}(?-u:\b)").expect("a rule"));

static PATH_TAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<(?:ROOT|TMP|HOME)>[^\s"'`]*"#).expect("a rule"));

static EXE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)crampet\.exe(?-u:\b)").expect("a rule"));

/// The values one normalisation replaces.
#[derive(Debug, Clone)]
pub struct Normaliser {
    /// `<ROOT>`: the checkout, with or without macOS's `/private`.
    pub root: PathBuf,
    /// `<HOME>`.
    pub home: Option<PathBuf>,
    /// `<TMP>`: a case's scratch folder, in both spellings macOS gives it.
    pub tmp: Option<PathBuf>,
    /// `<DEVICE>`: the simulator's name, in run reports.
    pub device: Option<String>,
    /// Whether to read Windows spellings too; this OS's by default.
    pub windows: bool,
}

impl Normaliser {
    pub fn new(root: &Path) -> Self {
        let home = ["HOME", "USERPROFILE"]
            .into_iter()
            .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
            .map(PathBuf::from);
        Self {
            root: root.to_owned(),
            home,
            tmp: None,
            device: None,
            windows: cfg!(windows),
        }
    }

    #[must_use]
    pub fn with_tmp(mut self, tmp: &Path) -> Self {
        self.tmp = Some(tmp.to_owned());
        self
    }

    #[must_use]
    pub fn with_device(mut self, device: &str) -> Self {
        self.device = Some(device.to_owned()).filter(|device| !device.is_empty());
        self
    }

    pub fn apply(&self, text: &str) -> String {
        let mut text = if self.windows {
            text.replace("\r\n", "\n")
        } else {
            text.to_owned()
        };
        for (pattern, placeholder) in self.paths() {
            text = pattern
                .replace_all(&text, NoExpand(placeholder))
                .into_owned();
        }
        if self.windows {
            text = PATH_TAIL
                .replace_all(&text, |found: &regex::Captures<'_>| {
                    found[0].replace('\\', "/")
                })
                .into_owned();
        }
        for (pattern, placeholder) in VALUES.iter() {
            text = pattern
                .replace_all(&text, NoExpand(placeholder))
                .into_owned();
        }
        if let Some(device) = &self.device {
            text = text.replace(device.as_str(), "<DEVICE>");
        }
        text = BUILD.replace_all(&text, "app <BUILD>").into_owned();
        if self.windows {
            text = EXE.replace_all(&text, "crampet").into_owned();
        }
        text
    }

    /// The path rules, longest first so a temp folder inside `$HOME` isn't half-replaced.
    fn paths(&self) -> Vec<(Regex, &'static str)> {
        let mut rules = Vec::new();
        if let Some(tmp) = &self.tmp {
            let real = std::fs::canonicalize(tmp).unwrap_or_else(|_| tmp.clone());
            let real = verbatim_stripped(&real.to_string_lossy());
            let short = real.strip_prefix("/private").unwrap_or(&real).to_owned();
            rules.push((self.spelled("", &real), "<TMP>"));
            rules.push((self.spelled("", &short), "<TMP>"));
            // As given too: the CLI prints the folder it was started in, and on Windows that's
            // TEMP's 8.3 spelling (`C:\Users\RUNNER~1\…`), which `canonicalize` expands.
            let given = verbatim_stripped(&tmp.to_string_lossy());
            if given != real {
                rules.push((self.spelled("", &given), "<TMP>"));
            }
        }
        rules.push((
            self.spelled("(?:/private)?", &self.root.to_string_lossy()),
            "<ROOT>",
        ));
        if let Some(home) = &self.home {
            rules.push((self.spelled("", &home.to_string_lossy()), "<HOME>"));
        }
        rules
    }

    /// A pattern for `path` after `prefix`; on Windows, with either separator and any case.
    fn spelled(&self, prefix: &str, path: &str) -> Regex {
        let pattern = if self.windows {
            let forward = regex::escape(&path.replace('\\', "/"));
            let back = regex::escape(&path.replace('/', "\\"));
            format!("{prefix}(?i:{forward}|{back})")
        } else {
            format!("{prefix}{}", regex::escape(path))
        };
        Regex::new(&pattern).expect("an escaped path")
    }
}

/// `path` without Windows' `\\?\` prefix, which `canonicalize` adds and the CLI doesn't print.
fn verbatim_stripped(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unix() -> Normaliser {
        Normaliser {
            root: PathBuf::from("/Users/me/crampet"),
            home: Some(PathBuf::from("/Users/me")),
            tmp: None,
            device: None,
            windows: false,
        }
    }

    #[test]
    fn a_path_is_replaced_longest_first() {
        // Given a path under the root, under /private, and under home
        let text = "/Users/me/crampet/fixtures and /private/Users/me/crampet and /Users/me/x\n";

        // When / Then the longest path is replaced first
        assert_eq!(
            unix().apply(text),
            "<ROOT>/fixtures and <ROOT> and <HOME>/x\n"
        );
    }

    #[test]
    fn both_spellings_of_the_scratch_folder_are_replaced() {
        // macOS's /var and /private/var: the same folder, spelled two ways.
        if cfg!(windows) {
            return;
        }

        // Given the scratch folder, in its real and short spellings
        let tmp = std::env::temp_dir();
        let real = std::fs::canonicalize(&tmp).unwrap();
        let real = real.to_string_lossy();
        let short = real.strip_prefix("/private").unwrap_or(&real);
        let normaliser = Normaliser {
            tmp: Some(tmp),
            ..unix()
        };

        // When / Then both spellings are replaced
        assert_eq!(
            normaliser.apply(&format!("{real}/a {short}/b")),
            "<TMP>/a <TMP>/b"
        );
    }

    #[test]
    fn ids_times_durations_and_builds_are_replaced() {
        // Given a text with a run id, a time, durations and a build id
        let text = "run 3F2504E0-4F89-11D3-9A0C-0305E82C3301 at 2026-12-06T10:00:00.123Z \
                    took 1 min 23.4 s, 0.4 s and 120 ms; app f49a6137a026\n";

        // When / Then each becomes its placeholder
        assert_eq!(
            unix().apply(text),
            "run <UUID> at <TIME> took <DUR>, <DUR> and <DUR>; app <BUILD>\n"
        );
    }

    #[test]
    fn word_boundaries_are_ascii() {
        // `é` isn't a word character to Perl's bytes, so the duration still matches.
        // When / Then a duration needs ASCII word boundaries
        assert_eq!(unix().apply("é12 ms"), "é<DUR>");
        assert_eq!(unix().apply("x12 ms 12 msx"), "x12 ms 12 msx");
    }

    #[test]
    fn the_device_is_replaced_before_the_build() {
        // Given a device name
        let normaliser = unix().with_device("iPhone 17");

        // When / Then the device is replaced before the build
        assert_eq!(
            normaliser.apply("on iPhone 17 (app 0123456789ab)"),
            "on <DEVICE> (app <BUILD>)"
        );
    }

    #[test]
    fn windows_spellings_are_replaced() {
        // Given Windows spellings of the root and home
        let normaliser = Normaliser {
            root: PathBuf::from(r"C:\a\crampet"),
            home: Some(PathBuf::from(r"C:\Users\me")),
            tmp: None,
            device: None,
            windows: true,
        };
        let text = "USAGE: crampet.exe run\r\n\
                    error: c:\\a\\crampet\\fixtures\\x.yaml and C:/a/crampet/y \
                    and `C:\\Users\\me\\.claude`\r\n";

        // When / Then they're replaced, with LF line endings
        assert_eq!(
            normaliser.apply(text),
            "USAGE: crampet run\n\
             error: <ROOT>/fixtures/x.yaml and <ROOT>/y and `<HOME>/.claude`\n"
        );
    }

    #[test]
    fn a_missing_windows_scratch_folder_is_replaced_as_given() {
        // A folder that doesn't exist: `canonicalize` fails, and the path as given is all
        // there is, as with TEMP's 8.3 spelling it can't expand to what the CLI printed.

        // Given a scratch folder that doesn't exist on disk
        let normaliser = Normaliser {
            root: PathBuf::from(r"D:\a\crampet"),
            home: None,
            tmp: Some(PathBuf::from(
                r"C:\Users\RUNNER~1\AppData\Local\Temp\crampet-parity.1",
            )),
            device: None,
            windows: true,
        };
        let text = "error: No Crampet project at \
                    C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\crampet-parity.1\\nope\\ or above it\n";

        // When / Then its path as given is replaced
        assert_eq!(
            normaliser.apply(text),
            "error: No Crampet project at <TMP>/nope/ or above it\n"
        );
    }

    #[test]
    fn windows_spellings_are_left_alone_elsewhere() {
        // When / Then Windows spellings are left alone on Unix
        assert_eq!(
            unix().apply("a\r\nb\\c crampet.exe"),
            "a\r\nb\\c crampet.exe"
        );
    }
}
