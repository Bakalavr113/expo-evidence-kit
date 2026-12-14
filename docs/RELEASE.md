# Release and Git handoff

## Local repository

The ZIP is a source snapshot without hidden Git metadata. Open the extracted expo-evidence-kit folder in VS Code. To preserve the prepared commit instead, download the companion Git bundle and clone it into a new directory.

```sh
git clone -b main expo-evidence-kit.bundle evidence-work
cd evidence-work
git remote remove origin
git log -1 --oneline
python3 tools/probe.py
```

If starting from the extracted ZIP instead, run git init -b main, review git status, then git add . and git commit -m "Plan offline evidence SDK". Only stage the project directory.

## GitHub handoff

Check `git remote` and `git branch -vv` first. The development checkout already tracks origin/feature/rust-core. Skip repository creation for an existing remote. For a fresh snapshot, select an owner and visibility before publishing. For a new private repository under your personal account, run from the project root after checking the GitHub login and reviewing tracked files.

```sh
gh auth login
gh auth status
git ls-files
gh repo create expo-evidence-kit --private --source=. --remote=origin --push
```

For an existing empty repository use git remote add origin with its URL and git push -u origin main. Never overwrite an existing history. Review rights, third-party notices and the license before making the repository public. Use short branches per E-ticket and PRs into main. Require green checks, review benchmark diffs and tag only the tested commit.

## Proposed milestones

| Tag | Audience | Exit gate |
|---|---|---|
| v0.0.1 | GitHub research preview | Reproducible data, SQL probe, limitations and roadmap. No npm release |
| v0.1.0-alpha.1 | Local testers | E01–E07, two release builds, baseline report and decision to continue |
| v0.2.0-alpha.1 | Invited developers | Multilingual retrieval, cancellation, deterministic replacement and deletion |
| v0.3.0-beta.1 | npm next | Optional generation, two independent trials, validation gates and clean-install tests |
| v1.0.0 | npm latest | Stable API, compatibility table, migration guide, license, device reports and documented rollback |

## Automation and release checklist

- CI now runs the SQL probe and checks fixture JSON. On adding code, include TypeScript lint, typecheck, unit tests, cargo fmt, clippy, Rust tests, binding generation drift and mobile builds. Run device performance tests independently of shared CI runners.
- Record supported Expo/RN versions, native ABI, minimum OS, model hash and example app version. Build iOS device and simulator slices and Android supported ABIs. Verify checksums and dependency notices.
- Check the package name again. A registry 404 is not permission to publish. Confirm the npm owner, module path, package files allowlist, peer dependencies and license. Keep example apps, weights, documents and environment files out of the tarball.
- In the actual package directory run npm pack --dry-run, then npm pack. Install that tarball in a fresh Expo application and build both platforms. Test development and release, upgrades from previous schema and cold launch offline.
- Prepare a changelog covering migrations, breaking changes, measured regressions and known limitations. Publish the approved prerelease under the next tag. Run npm publish --dry-run --tag next before the real release. Use an authenticated publishing workflow. Verify an independent install by version before promoting latest.
- If broken, stop promotion, redirect the affected distribution tag to the previous compatible version, deprecate the bad version and release a patch. Existing pinned installations need an app update. Preserve a compatible database backup before migrations and test restoration. Native binary changes require a new app build.
