# GitHub automation

## Purpose

- `workflows/` owns GitHub Actions for this repository.

## Local Contracts

- `workflows/push.yml` optionally notifies Discord on branch pushes when `DISCORD_COMMIT_HOOK` is configured.
- `workflows/ci.yml.disabled` and `workflows/release.yml.disabled` preserve the supplied templates. they target a different app; replace their app-specific steps before enabling them.
- app checks and packaging run on Windows. publish both the setup and portable `.exe` to tagged releases.

## Verification

- `git diff --check`
