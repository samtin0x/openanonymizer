# Releasing OpenAnonymizer

> **How a release happens.** Every push to `main` runs release-please, which keeps a release PR open. Merging it
> tags the release and starts the publish jobs, which wait for approval on the `release` environment.

Every artefact ships under one version, worked out from the Conventional Commits on `main`:

| Channel | Artefact | Built by |
| --- | --- | --- |
| crates.io | `openanonymizer-stdnum`, `openanonymizer-model`, `openanonymizer-core`, `openanonymizer`, `openanonymizer-cli` (each crate without `publish = false`) | `cargo publish --workspace` |
| PyPI | `openanonymizer`: abi3 wheels (manylinux x86_64/aarch64, musllinux x86_64/aarch64, macOS x86_64/arm64, Windows x64) and an sdist | maturin |
| npm | `openanonymizer` (napi-rs) with 5 platform packages `openanonymizer-<platform>`, and `@openanonymizer/wasm` (web and Node.js in one package) | cargo / cargo-zigbuild, wasm-pack |
| Go | tag `bindings/go/vX.Y.Z` on a commit that vendors prebuilt static libraries (linux/darwin, amd64/arm64) | cargo |
| GitHub Release `vX.Y.Z` | CLI archives for 7 targets (with Microsoft's ONNX Runtime library for Linux glibc, macOS arm64 and Windows), C ABI archives, CycloneDX SBOMs, `SHA256SUMS`, build provenance attestations (public repository only) | cargo / cargo-zigbuild |

Every package carries `LICENSE` (BUSL-1.1), `THIRD_PARTY_NOTICES` and `COPYING.LESSER`. Each version's Change Date is
four years after its first public release, so the GitHub Release date matters.

## Workflows and files

| File | What it does |
| --- | --- |
| `.github/workflows/ci.yml` | fmt, clippy, tests on Linux/macOS/Windows, MSRV per crate, cargo-deny, docs, fuzz build, every binding's build and smoke test, `cargo xtask release-check`. The job **CI result** sums them up. |
| `.github/workflows/pr-title.yml` | **Conventional Commits** check on the PR title, which becomes the squash commit on `main`. |
| `.github/workflows/release.yml` | `release-please` → `plan` → `audit` + builds → `builds-ok` → `publish-crates`, `publish-pypi`, `publish-npm`, `publish-github`, `publish-go` → `finalize`. |
| `.github/release-please-config.json`, `.github/.release-please-manifest.json` | Which commit types release, and the files that carry the version (`extra-files`). |
| `cargo xtask release-check [--tag vX.Y.Z]` | Every version string agrees, matches the tag, and `CHANGELOG.md` has its section. `cargo xtask version` prints the version. |
| `cargo xtask package-locks`, `crates-publish`, `vendor-go-module` | Release steps, each runnable locally. |
| `.github/scripts/` | `smoke-compare.sh`, `assemble-wasm-package.mjs`, `npm-publish.mjs`, `fetch-onnxruntime.sh`. |
| `.cargo/deny.toml` | Licences, advisories, bans and sources. |

## Safety switches

Three independent locks prevent an accidental publish:

1. **The repository variable `OPENANONYMIZER_PUBLISH`.** Until it is `true`, every release run is a dry run and the
   GitHub Release stays a draft. To publish a release tagged while it was off, run the workflow with that `tag` and
   `dry_run` unchecked.
2. **The `release` environment.** Every real publish job waits for a required reviewer.
3. **Package locks.** `publish = false` in a crate, `"private": true` in `bindings/node/package.json` and
   `pkg.private = true` in `tools/set_wasm_package_name.js`. A real run that selects a locked channel fails in
   `plan`, before any build. PyPI has no package lock; only switches 1 and 2 hold it back.

## Cutting a release

1. **Merge PRs with Conventional Commit titles.** `feat` bumps the minor version; `fix`, `perf`, `deps` and
   `revert` the patch; `!` or a `BREAKING CHANGE:` footer the major (the minor while on 0.x). Other types do not
   release on their own. The squash commit has no body, so type footers (`BREAKING CHANGE:`, `Release-As:`) into the
   "extended description" box of the squash-merge dialog, or use `!` in the title.
2. **release-please keeps a release PR open** (`chore(main): release X.Y.Z`). It updates `CHANGELOG.md` and the
   version in `Cargo.toml`, `Cargo.lock`, `bindings/node/package.json` and `bindings/node/package-lock.json`.
   Python and WASM read the version from Cargo; Go uses tags.
3. **Merge the release PR** when CI is green. GitHub runs no CI on PRs opened with `GITHUB_TOKEN`: set up the
   GitHub App (setup step 6), push an empty commit (`git commit --allow-empty -m "ci: run checks"`), or close and
   reopen the PR.
4. **The merge creates the tag `vX.Y.Z` and a draft GitHub Release.** In the same run, `plan` checks the run may
   publish and runs `cargo xtask release-check --tag vX.Y.Z`; `audit` runs cargo-deny; the build jobs build and
   smoke-test every artefact against `bindings/smoke/expected.jsonl`; `builds-ok` passes when all of them did.
5. **Approve the deployment.** The five publish jobs wait on `release`. In "Review deployments", select all and
   approve once; they publish in parallel.
6. **`finalize`** takes the release out of draft, only when the run covered every channel and all publish jobs
   succeeded.

**First release.** It is 0.1.0. Merge a PR whose title is `feat`, `fix`, `perf`, `deps` or `revert`, or a PR titled
`chore: release 0.1.0` with `Release-As: 0.1.0` typed into the squash dialog's extended description.

**Pre-releases.** Type `Release-As: 0.3.0-rc.1` into the squash dialog's extended description. npm publishes under
the `next` dist-tag, PyPI normalises the version to `0.3.0rc1`, and the GitHub Release is marked as a pre-release.

**Model and ONNX Runtime pins.** Before a release, set `REVISION` in `crates/openanonymizer-model/src/published.rs`
to the commit hash of the model upload, not a branch name. To move to a new ONNX Runtime version, check it against
the judge golden outputs ([golden.md](golden.md), with `ORT_DYLIB_PATH` pointing at the new library), then update the
pins in `.github/scripts/fetch-onnxruntime.sh` (cp312 wheel URLs and sha256 from
`https://pypi.org/pypi/onnxruntime/VERSION/json`). If the minimum moves, also update the Python extra, the npm
optional dependency and [modes.md](modes.md).

## Dry run

Actions → Release → Run workflow, with `dry_run` checked (the default). With `tag` empty it builds the selected
branch; with `tag` set (`v0.2.0`) it builds that tag. Publish jobs only validate: `cargo publish --dry-run`,
`twine check --strict`, `npm publish --dry-run`, the Go vendoring commit is built and tested but not pushed, and the
release assets are listed. Dry runs use the `release-dry-run` environment: no approval, no secrets.

## Recovery

A version can never be replaced on crates.io, PyPI or npm. Every publish step skips what already exists, so a re-run
resumes where the last one stopped:

- **"Re-run failed jobs"** re-runs the failed publish job and `finalize`.
- **Run workflow** with `tag: vX.Y.Z`, `dry_run` unchecked and `only: all` rebuilds everything; published channels
  skip.
- `only: <channel>` publishes one channel and leaves the release a draft. Finish with `only: all`, or
  `gh release edit vX.Y.Z --draft=false --latest`.

Real runs start from `main` only, for a tag on `main`. If a tagged release's build is broken, fix forward: merge the
fix, release the next patch version and delete the broken draft. The tag rulesets block deleting the tag.

## One-time setup

1. **Pull requests:** squash merging only, default message "Pull request title"; delete head branches automatically.
2. **Actions:** workflow permissions "Read repository contents"; allow GitHub Actions to create and approve pull
   requests. Every action is pinned to a full commit SHA.
3. **Rulesets:** on `main`, require a PR and the checks **CI result** and **Conventional Commits**, block force
   pushes and deletion. On tags `v*`
   and `bindings/go/v*`, restrict updates and deletions.
4. **Environments:** `release` with a required reviewer and deployments from `main` only; `release-dry-run` with no reviewers and no secrets.
5. **Registries.** Remove the package locks of the channels to publish (the binding crates stay `publish = false`).
   - crates.io: first publish with an API token (scopes `publish-new`, `publish-update`, limited to
     `openanonymizer*`) stored as the `CARGO_REGISTRY_TOKEN` secret of `release`. Then add a trusted publisher per
     crate (owner `samtin0x`, repository `openanonymizer`, workflow `release.yml`, environment `release`) and delete
     the token. The workflow uses OIDC when the secret is absent.
   - PyPI: add a pending trusted publisher with the same values. No token is needed.
   - npm: create the `openanonymizer` organisation. First publish with a short-lived granular token (read and write
     on all packages and the scope) stored as the `NPM_TOKEN` secret of
     `release`. Then add a trusted publisher to each of the 7 packages and delete the token.
   - Go: nothing to register.
6. **Optional GitHub App for the release PR,** so CI runs on it: permissions Contents, Pull requests and Issues
   (read and write), installed on the repository. Store its client ID as the variable `RELEASE_APP_CLIENT_ID` and a
   private key as the repository secret `RELEASE_APP_PRIVATE_KEY`.
7. **Turn publishing on:** run a dry run on `main`; when green, set the repository variable
   `OPENANONYMIZER_PUBLISH` to `true`.
8. **When the repository is public:** npm provenance, PyPI attestations and GitHub build attestations switch on by
   themselves. Enable "Private vulnerability reporting".

## Local checks for workflow changes

```sh
brew install actionlint zizmor shellcheck cargo-deny
actionlint .github/workflows/*.yml
zizmor --persona pedantic .github/
cargo deny --config .cargo/deny.toml check
cargo xtask release-check
cargo publish --workspace --dry-run --locked  # once crates are publishable
```
