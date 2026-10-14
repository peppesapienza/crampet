#!/usr/bin/env bash
# Runs check-commit-message.sh over every non-merge commit in <base>..<head>.
#
#   scripts/check-commit-range.sh [--check-issues] <base> [<head>]
#
# `--check-issues` also verifies that every issue a commit links exists (needs `gh`, authenticated).
# Used by .github/workflows/commits.yml. Locally: scripts/check-commit-range.sh origin/main
# Unlike the commit-msg hook it rejects `fixup!`/`squash!` commits: they must be autosquashed first.
set -euo pipefail

check_issues=false
if [[ "${1:-}" == "--check-issues" ]]; then
  check_issues=true
  shift
fi

base="${1:?usage: check-commit-range.sh [--check-issues] <base> [<head>]}"
head="${2:-HEAD}"

root="$(git rev-parse --show-toplevel)"
repo="${GITHUB_REPOSITORY:-}"
if $check_issues && [[ -z "$repo" ]]; then
  repo="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
fi

message="$(mktemp)"
trap 'rm -f "$message"' EXIT

commits="$(git rev-list --no-merges --reverse "$base..$head")"
if [[ -z "$commits" ]]; then
  echo "No commits to check in $base..$head."
  exit 0
fi

failed=0
checked_issues=""
while read -r sha; do
  git log -1 --format=%B "$sha" >"$message"
  problems=""

  if ! output="$("$root/scripts/check-commit-message.sh" "$message" 2>&1)"; then
    problems="$(sed -n '1p' <<<"$output")" # the reason; the format help is printed once at the end
  elif $check_issues; then
    # `Closes #12` or `Refs owner/repo#12` lines, as check-commit-message.sh accepts them.
    refs="$(grep -oiE '^(closes|fixes|resolves|refs):? +([A-Za-z0-9._-]+/[A-Za-z0-9._-]+)?#[0-9]+' "$message" \
      | sed -E 's/^[A-Za-z]+:? +//' || true)"
    while read -r ref; do
      [[ -n "$ref" ]] || continue
      grep -qxF "$ref" <<<"$checked_issues" && continue
      checked_issues+="$ref"$'\n'
      ref_repo="${ref%#*}"
      number="${ref##*#}"
      if ! gh api "repos/${ref_repo:-$repo}/issues/$number" --silent 2>/dev/null; then
        problems+="Issue $ref doesn't exist (or isn't readable)."$'\n'
      fi
    done <<<"$refs"
  fi

  if [[ -n "$problems" ]]; then
    failed=1
    echo "✗ $(git log -1 --format='%h %s' "$sha")"
    sed 's/^/    /' <<<"$problems"
    echo
  else
    echo "✓ $(git log -1 --format='%h %s' "$sha")"
  fi
done <<<"$commits"

if ((failed)); then
  cat <<'HINT'
Commits need the form `type(scope)!: subject` and a `Closes #N` / `Refs #N` line in the body.
Fix them with `git rebase -i` (reword) or `git commit --fixup` + `git rebase -i --autosquash`.
Details: AGENTS.md › Conventions, or run scripts/check-commit-message.sh on a message file.
HINT
fi
exit "$failed"
