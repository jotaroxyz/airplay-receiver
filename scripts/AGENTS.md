# Build scripts

## Purpose

- `build-installer.ps1` builds the release exe, the portable copy, and the Inno Setup installer into `dist/`.

## Ownership

- Owns artifact names, version parsing, cargo invocation, and ISCC discovery.

## Local Contracts

- Runs `cargo build --release --locked` from the repo root.
- Version comes from `-Version` or the first `version = "..."` line in `Cargo.toml`.
- Writes `dist\airplay-receiver-portable.exe` (copy of `target\release\airplay-receiver.exe`) and `dist\airplay-receiver-setup.exe` via `installer\airplay-receiver.iss`.
- Finds `ISCC.exe` on `PATH`, in `Program Files` / `Program Files (x86)`, or in `%LOCALAPPDATA%\Programs\Inno Setup 6`.
- Must work in both Windows PowerShell 5.1 and PowerShell 7 (`pwsh`).
- Exits nonzero on cargo or ISCC failure and prints artifact sizes on success.

## Work Guidance

- Keep artifact names stable: `.github/workflows/release.yml` uploads them unchanged.

## Verification

- Run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-installer.ps1` and confirm both `dist\` artifacts exist.

## Child DOX Index

- None.
