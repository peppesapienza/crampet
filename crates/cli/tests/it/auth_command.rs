use crampet_cli::commands::AuthCommand;

#[test]
fn an_assignment_splits_at_its_first_equals_and_needs_a_name() {
    // Given assignments, with what each reads as (`None`: refused)
    for (assignment, expected) in [
        (
            "ANTHROPIC_BASE_URL=https://gw?a=b",
            Some(("ANTHROPIC_BASE_URL", Some("https://gw?a=b"))),
        ),
        (
            "AWS_SECRET_ACCESS_KEY",
            Some(("AWS_SECRET_ACCESS_KEY", None)),
        ),
        ("AWS_REGION=", Some(("AWS_REGION", Some("")))),
        ("", None),
        ("=value", None),
    ] {
        // When it's split
        let split = AuthCommand::assignment(assignment).ok();

        // Then the name and the value come apart
        let split = split
            .as_ref()
            .map(|(name, value)| (name.as_str(), value.as_deref()));
        assert_eq!(split, expected, "{assignment:?}");
    }
}
