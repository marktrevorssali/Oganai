# Oganai — Autonomous Housekeeper (prototype)

Phase 1 prototype: read-only scanner that indexes files into a local SQLite database.

Run the CLI from the workspace root:

```bash
cd oganai-cli
cargo run --release -- <path-to-scan> ../oganai.db
```

The scanner is intentionally read-only in Phase 1 and only writes metadata to the local DB.

Packaging and CI:

- A basic CI workflow is added at `.github/workflows/ci.yml` to build and run tests.
- Packaging (installers) should be created per-OS using Tauri bundler (when UI completed) or platform packagers.
