# Packaging and installers

This project contains helper scripts and guidance for packaging Oganai.

Linux (user):

- Build `oganai-daemon` and install to `~/.local/bin/oganai-daemon` then run `scripts/register_systemd.sh` to register the systemd user service.

Windows:

- Build the release binaries using `cargo build --release` or use `cargo tauri build` when UI is ready.
- Use `scripts/register_task_scheduler.ps1` to create a user Task Scheduler entry that starts the daemon at logon.

Cross-platform distribution recommendation:

- When the UI is ready, use Tauri bundler to produce platform-native installers for Windows (MSI/EXE), macOS (DMG), and Linux (AppImage / DEB / RPM).
