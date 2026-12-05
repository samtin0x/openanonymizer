<!--
The PR title becomes the squash-merge commit on main and drives the release (Conventional Commits):
  feat(scope): ...   new behaviour             -> minor version
  fix(scope): ...    bug fix                   -> patch version
  perf / deps / revert                         -> patch version
  feat!: ... (the "!" in the title)            -> breaking (minor while 0.x)
  A "BREAKING CHANGE:" or "Release-As:" footer reaches main only when typed into the
  squash-merge dialog's extended description; footers in this PR's commits are dropped.
  docs / refactor / test / build / ci / chore / style: no release on their own
Scopes: see CONTRIBUTING.md ("Commits and pull requests").
-->

## What and why

## How it was tested

- [ ] `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [ ] `cargo test` (includes the golden fixture of synthetic texts)
- [ ] Bindings touched: `bindings/smoke/run_all.sh` prints "identical" for every binding
- [ ] Detection behaviour changed: golden gate run locally with `tools/run_golden.sh` (results summarised as
      counts only; no corpus text in the PR)

## Checklist

- [ ] The PR title is a Conventional Commit and says what users will notice
- [ ] Public API or output format changed: docs and the bindings' READMEs updated
- [ ] `bindings/smoke/expected.jsonl` changed only on purpose (explained above)
- [ ] No evaluation-corpus text, secrets or real personal data in code, tests, fixtures or this description
