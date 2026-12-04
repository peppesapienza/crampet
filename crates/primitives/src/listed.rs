/// `a`, `a and b`, `a, b and c`: several names in a message.
pub trait Listed {
    fn listed(&self) -> String;
}

impl<S: AsRef<str>> Listed for [S] {
    fn listed(&self) -> String {
        match self {
            [] => String::new(),
            [only] => only.as_ref().to_owned(),
            [rest @ .., last] => {
                let rest: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
                format!("{} and {}", rest.join(", "), last.as_ref())
            }
        }
    }
}
