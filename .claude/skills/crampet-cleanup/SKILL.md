---
name: crampet-cleanup
description: Scan Crampet's local and remote branches and git worktrees, report which are merged or abandoned, then delete them once the owner says yes. Use when asked to clean up, prune or scan branches and worktrees, or to check whether a PR's branch is merged.
---

# Crampet branch and worktree cleanup

Keep only what is still in use: open PRs, branches with work that isn't in `main`, and worktrees of live
sessions. Everything else goes, locally and on `origin`. Scan first, report, delete only after a yes.

## 1. Scan (changes nothing)

Run from the main checkout. Use `bash -c` for loops: the shell is zsh and doesn't split an unquoted variable.

```bash
git fetch --prune -q
git worktree list
git branch -vv
git branch -r
gh pr list --state open --json number,headRefName -q '.[]|"\(.number) \(.headRefName)"'
# commits a branch has that main lacks (patch-aware, so rebase-merged PRs count as merged)
for b in $(git for-each-ref --format='%(refname:short)' refs/heads refs/remotes/origin | grep -v -e '/HEAD$' -e '^origin$' -e 'main$'); do
  echo "$b unique: $(git cherry origin/main $b | grep -c '^+')"
done
# uncommitted files per worktree, and what is under .claude/worktrees
for w in $(git worktree list --porcelain | awk '/^worktree /{print $2}' | tail -n +2); do echo "$(basename $w): $(git -C $w status --short | wc -l) dirty"; done
ls .claude/worktrees
```

Never use `git branch --merged`: PRs are rebase-merged, so merged branches look unmerged.

## 2. Classify

- **Keep**: a head branch of an open PR; a branch with `unique > 0` that is not a stale copy; a worktree with
  uncommitted files; the checkout the user is working in (the main checkout's current branch, even without a
  remote).
- **Check before deciding** a branch with `unique > 0`: for each commit, look for the same subject in `main`
  (`git log origin/main --oneline --fixed-strings --grep="<subject>"`) and compare sizes
  (`git show <h> --stat`). A match under another hash is a rebased copy: treat the branch as merged. A PR the user
  says is merged: confirm with `gh pr view N --json state,mergedAt`.
- **Merged**: `unique == 0` and no open PR. Delete, locally and on the remote.
- **Worktrees**: clean and on merged work (a detached HEAD at a merged commit or a merged branch) can go, but a
  clean worktree may be a session still running. List them and ask which to keep. State changes between scans:
  new worktrees and branches appear from other sessions, so rescan right before deleting.

## 3. Report, then ask

Give four groups: keep (open PRs, unmerged work, dirty worktrees), merged branches (local and remote, noting
local-only ones), worktrees on merged work, and anything uncertain. Name the exact branches and worktrees. End with
one question: delete the merged ones and remove the clean worktrees, keeping the rest? Don't delete before the yes.

## 4. Delete (after the yes)

Remove worktrees first (a branch checked out in a worktree can't be deleted), then branches, then remote refs.
Re-check each branch's `unique` count in the loop and skip it if it changed.

```bash
bash -c '
for w in <worktree-dirs>; do git worktree remove .claude/worktrees/$w; done
git worktree prune
for b in <branches>; do
  [ "$(git cherry origin/main $b | grep -c "^+")" = 0 ] && git branch -D $b || echo "SKIP $b"
done
for b in <branches-with-a-remote>; do git push origin --delete $b; done'
```

- Use `-D` for local branches: rebased commits make `-d` refuse. The `unique == 0` check above is the safety.
- Never `--force` a worktree remove. If it refuses because of changes, keep that worktree and say so.
- A local-only branch has no remote: `git push origin --delete` errors with "remote ref does not exist". That's
  fine, ignore it.
- A worktree folder can survive `git worktree remove` when a build (Xcode indexer, `swift-build`) is writing
  into it. Check `pgrep -fl <name>`; once it's gone, `rm -rf` that one folder under `.claude/worktrees/`.
- Don't touch the user's current branch, an open PR's branch, or a dirty worktree.

## 5. Report

Finish with what was deleted (branches local/remote, worktrees), what remains and why (open PR numbers,
unmerged work, dirty or possibly live worktrees), and anything new that appeared during the cleanup.
