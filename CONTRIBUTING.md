# Contributing to kabe

Thanks for your interest in kabe! You do not need to write code to help: bug reports, docs and testing on your setup all count.

- [Ways to help](#ways-to-help)
- [Report a bug](#report-a-bug)
- [Set up](#set-up)
- [Where things live](#where-things-live)
- [Before you open a PR](#before-you-open-a-pr)
- [Shaders and other wallpaper programs](#shaders-and-other-wallpaper-programs)
- [After you open a PR](#after-you-open-a-pr)
- [Using AI Tools](#using-ai-tools)
- [Questions](#questions)

## Ways to help

- **Report a bug** or ask for a feature in the [issues](https://github.com/LargeModGames/kabe/issues).
- **Test on your setup.** Try kabe on your OS, GPU, compositor and monitors and tell us what breaks.
- **Write code.** Open an issue first for a new feature or a large refactor.

## Report a bug

Tell us the kabe version (`kabe --version`), your OS, your GPU and your monitors (count, resolution, scale). On Linux, also name the compositor and its version.

When a shader renders wrong, name the shader. Attach the shader file only when you may share it.

## Set up

1. Install Rust with [rustup](https://rustup.rs). The minimum version is the `rust-version` in `Cargo.toml`.
2. Fork the repo, clone your fork, and make a branch from `main`.

## Where things live

| Path | What it is |
|---|---|
| `crates/kabe/` | The wallpaper renderer and its commands |

## Before you open a PR

Run the local gate:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Also run any cargo command after you edit a `Cargo.toml`, so `Cargo.lock` updates.

Add or update tests when you change behavior, and add a line under `Unreleased` in [`CHANGELOG.md`](CHANGELOG.md) for a change users notice.

## Shaders and other wallpaper programs

- Never commit a third-party shader, image or wallpaper, also not as a test fixture, unless its licence permits it and you name the licence. Shadertoy shaders have a non-commercial licence unless their author says otherwise.
- Do not copy code from other wallpaper programs.

## After you open a PR

- **Title:** `type(scope): subject`, with a type in use here (`feat`, `fix`, `perf`, `refactor`, `docs`, `chore`, `ci`, `test`), for example `fix(wayland): draw again after the output comes back`.
- **Description:** what changed and why, and the commands you ran under Testing.
- **`Fixes #N`:** only when the PR fixes the whole issue, because the issue closes on merge. For part of an issue, write `Part of #N`.
- A maintainer reviews and squash-merges the PR.

### Using AI Tools

AI tools are welcome. How you wrote the code matters less than whether you checked it. You are the author of your PR, whatever wrote the first draft:

- Read your whole diff before you open the PR, and be ready to explain any line of it.
- Run the checks yourself and paste their output under Testing. Do not claim a check you did not run.
- Change only what the issue is about. No unrelated rewrites or deletions.
- Write the description yourself: what changed and why. A copy of the issue text or generic filler tells a reviewer nothing.

PRs that ignore the issue, delete unrelated content, or claim checks that were never run are closed without a detailed review.

## Questions

Open an [issue](https://github.com/LargeModGames/kabe/issues). We are happy to help.
