# GitHub automation

## Purpose

- `workflows/` owns GitHub Actions for this repository.

## Local Contracts

- `workflows/ci.yml`: Windows-only checks on pushes and pull requests: `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo build --release --locked`.
- `workflows/release.yml`: runs on `v*` tags and `workflow_dispatch`. On tags it checks the tag against the `Cargo.toml` version, installs Inno Setup 6, runs `scripts/build-installer.ps1`, uploads `dist/airplay-receiver-setup.exe` and `dist/airplay-receiver-portable.exe` as artifacts, and publishes both to the GitHub release with `RELEASE_TOKEN` (a token owned by `jotaroxyz`, so releases are authored by that account). `RELEASE_TOKEN` is required for tagged releases; optional `DISCORD_RELEASE_HOOK` posts a release embed and optional `DISCORD_ROLE_ID` pings that role.
- `workflows/push.yml`: optional Discord notification on branch pushes when `DISCORD_COMMIT_HOOK` is configured.
- No Linux jobs. CI and branch pushes use only the default token; tagged releases require `RELEASE_TOKEN`.

## Work Guidance

- Keep release asset names in sync with `scripts/AGENTS.md` and `installer/AGENTS.md`.

## Verification

- `git diff --check` and a YAML parse of `.github/workflows/*.yml`.

## Child DOX Index

- None.
