# Installer

## Purpose

- `airplay-receiver.iss` is the Inno Setup 6 script for the per-user Windows installer.

## Ownership

- Installer owns install layout, shortcut tasks, uninstall cleanup, and running-app shutdown during install/uninstall.

## Local Contracts

- Installs with `PrivilegesRequired=lowest` into `{localappdata}\jotaroxyz\airplay-receiver`.
- `{localappdata}\jotaroxyz` is marked `uninsneveruninstall`; `[UninstallDelete]` removes `{app}` recursively.
- Shortcut tasks: `startmenuicon` (checked by default) and `desktopicon` (unchecked by default) create `{autoprograms}\AirPlay Receiver` and `{autodesktop}\AirPlay Receiver`.
- `CloseRunningReceiver` posts `WM_CLOSE` to the hidden tray window class `AirPlayReceiverTray`, waits for it to exit, then falls back to `taskkill /F /IM airplay-receiver.exe`. It runs from `PrepareToInstall` and `CurUninstallStepChanged(usUninstall)`.
- Stable `AppId`; never change it without breaking upgrade/uninstall matching.
- Inputs from repo root: `target\release\airplay-receiver.exe`, `LICENSE`, `THIRD_PARTY_NOTICES.md`, `assets\icon.ico`.
- Output: `dist\airplay-receiver-setup.exe`.
- Inno Pascal external functions take `String` parameters for Unicode Win32 APIs, not `PChar`.

## Work Guidance

- Keep `AppVersion` overridable with `/DAppVersion=` and output name with `/DOutputName=`.
- Do not add admin-required steps (for example firewall rules); Windows handles the firewall prompt for the app.

## Verification

- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-installer.ps1`
- Silent install/uninstall smoke test: verify shortcuts, shortcuts removal, app folder removal, and intact sibling folders under `%LOCALAPPDATA%\jotaroxyz`.

## Child DOX Index

- None.
