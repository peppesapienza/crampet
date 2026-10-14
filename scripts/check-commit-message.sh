#!/usr/bin/env bash
# Validates a commit message against Conventional Commits 1.0.0.
#
#   scripts/check-commit-message.sh [--allow-autosquash] <message-file>
#
# Format of the first line: type(scope)!: subject
# The body or footer must link a GitHub issue: a line like `Closes #12`, `Fixes #12`, `Resolves #12`
# or `Refs #12` (optionally `owner/repo#12`). Merge and revert messages are exempt.
# Used by .githooks/commit-msg. `--allow-autosquash` accepts `fixup!`, `squash!` and `amend!`
# commits, which are meant to be folded away with `git rebase -i --autosquash` before merging.
set -euo pipefail

types="feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert"
max_length=100

allow_autosquash=false
if [[ "${1:-}" == "--allow-autosquash" ]]; then
  allow_autosquash=true
  shift
fi

file="${1:?usage: check-commit-message.sh [--allow-autosquash] <message-file>}"

# What git keeps of the message: nothing from the scissors line on (`git commit -v` appends the
# diff there) and no comment lines. The header is the first line left.
message="$(sed '/^# -* >8 -*$/,$d' "$file" | grep -v '^#' || true)"
header="$(sed -n '1p' <<<"$message")"

# Git generates these itself.
if [[ "$header" =~ ^(Merge|Revert)\  ]]; then
  exit 0
fi
if $allow_autosquash && [[ "$header" =~ ^(fixup|squash|amend)!\  ]]; then
  exit 0
fi

fail() {
  cat >&2 <<MESSAGE
Invalid commit message: $1

  $header

Expected: <type>(<scope>)!: <subject>
  types:  ${types//|/, }
  scope:  optional, lowercase (e.g. flows, execution, device-ios, engine, cli, app, docs)
  !:      optional, marks a breaking change
Example:  feat(flows): read the M1 flow format

          Closes #12

Every commit links a GitHub issue in the body or footer with
Closes, Fixes, Resolves or Refs followed by #<number> (or <owner>/<repo>#<number>).

Spec: https://www.conventionalcommits.org/en/v1.0.0/
MESSAGE
  exit 1
}

[[ -n "$header" ]] || fail "the message is empty"
[[ "$header" =~ ^($types)(\([a-z0-9][a-z0-9-]*\))?!?:\ .+ ]] \
  || fail "the first line must start with a type, an optional scope and a colon"
[[ ! "$header" =~ :\ [[:space:]] ]] || fail "the subject must not start with whitespace"
(( ${#header} <= max_length )) || fail "the first line is longer than $max_length characters"

# The issue link goes below the header, so a reference in the subject doesn't count.
body="$(sed '1d' <<<"$message")"
grep -qiE "^(closes|fixes|resolves|refs):? +([A-Za-z0-9._-]+/[A-Za-z0-9._-]+)?#[0-9]+" <<<"$body" \
  || fail "no GitHub issue is linked (add a line such as 'Closes #12' to the body)"
