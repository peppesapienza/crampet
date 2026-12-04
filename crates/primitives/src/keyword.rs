/// A closed set of words Crampet owns (a role, a platform): Swift's `RawRepresentable &
/// CaseIterable` over `String`. Readers use it to refuse an unknown word and list the valid ones.
pub trait Keyword: Copy + 'static {
    /// Every case, in declaration order.
    const ALL: &'static [Self];

    /// The word as files and wire formats spell it.
    fn as_str(self) -> &'static str;

    /// The case spelled `word`, exactly.
    fn from_keyword(word: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|case| case.as_str() == word)
    }
}

/// Implements `Keyword` for an enum whose serde names are the same words.
macro_rules! keywords {
    ($type:ty { $($case:ident => $word:literal),+ $(,)? }) => {
        impl $crate::Keyword for $type {
            const ALL: &'static [Self] = &[$(Self::$case),+];

            fn as_str(self) -> &'static str {
                match self {
                    $(Self::$case => $word),+
                }
            }
        }
    };
}

pub(crate) use keywords;
