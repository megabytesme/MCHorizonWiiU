# Releasing MCHorizonWiiU (Two-Track Release Architecture)

MCHorizonWiiU decouples **Launcher releases (Track A)** from **Per-Engine releases (Track B)** so that launcher updates never re-upload engine `.rpx` files, and engine bugfixes or new Minecraft versions never steal GitHub's `Latest` release badge.

## Track A — Launcher Releases (`v<ver>`)

- Holds GitHub's `Latest` badge when published as a non-prerelease.
- Uses **evergreen versionless filenames** so `/releases/latest/download/<filename>` links in `README.md` stay stable:
  - `MCHorizonWiiU-SD.zip`
  - `MCHorizonWiiU.wuhb`
  - `releases-v1.json`
  - `SHA256SUMS.txt`
- Never bundles engine `.rpx` binaries or `horizon-oracles-*.zip`.

```bash
python tools/cut_release.py --mode launcher --version 1.0.0 --artifacts-dir ./dist/launcher
```

## Track B — Individual Engine Releases (`engine-<mc_ver>-v<engine_ver>`)

- Always published with `--latest=false` so it never replaces the Launcher as `Latest`.
- Contains **only** that single Minecraft version's artifacts:
  - `horizon-engine-<mc_ver>.rpx`
  - `horizon-oracles-<mc_ver>.zip`
  - `engine.json`
  - `SHA256SUMS.txt`
- Automatically generates a **Dual Changelog** (`Launcher / Port Changes` + `Upstream Horizon Nightly Changes`), updates `catalog/releases-v1.json`, and syncs `releases-v1.json` onto the active Launcher release (`gh release upload <latest_launcher_tag> catalog/releases-v1.json --clobber`).

```bash
python tools/cut_release.py --mode engine --mc-version 26.4.1 --engine-version 1.0.1 \
  --artifacts-dir ./dist/engine-26.4.1 --horizon-repo ../upstream-horizon \
  --prev-horizon-commit 02ad9d395e --new-horizon-commit <new_sha>
```
