# MCHorizonWiiU

MCHorizonWiiU is an unofficial Nintendo Wii U port of [Horizon](https://github.com/horizon-rust/horizon), a Rust client for Minecraft: Java Edition. This repository owns the CafeOS port. The builder recreates the upstream workspace at a pinned Git commit and applies the Wii U patch series.

**Current channel: development.** Horizon Night is the on-console launcher. It manages local offline profiles, prepared installations, saved-world selection, server bookmarks, and controller preferences. The combined RPX enters the native game and returns to Night in the same process. Display and input use the Wii U's TV and GamePad support through WUT and native GX2. The renderer is still under development. See the [GX2 checkpoint](wiiu/RENDERER_CHECKPOINT.md) and the [feature matrix](docs/launcher-features.md) for coverage.

Horizon Night supports offline profiles and Microsoft device sign-in for accounts that own Minecraft: Java Edition. Account refresh credentials are stored per profile with PIN protection by default. Night also hosts its own [HTTPS Agent Control endpoint](docs/mcp/README.md) with local GamePad approval. The original [encrypted LAN control transport](wiiu/game-bridge/agent-control.md) remains available for diagnostics.

## Build and install

1. Read the [Windows and WSL builder guide](docs/builder.md) and [Cafe toolchain requirements](docs/inputs.md).
2. Select a compatible client and patch. Prepare dependencies and supply your own Minecraft: Java Edition 26.3 installation and matching JARs to prepare private resources.
3. Build the RPX and WUHB. Copy the package and prepared resource directory to a scratch SD as described in the builder guide.

The builder is a desktop packaging tool. Gameplay and local launcher operations run on the console. Night can select installed, compatible resource preparations. The project has no in-console compiler or installer for upstream nightlies.

## Validation

The [November 20 Nightly migration](docs/nightly-2026-11-20.md) records the pinned source, candidate hashes and current validation. The [0.7.0 unified validation](docs/releases/client-v0.7.0.md) records the rollback build. The [Night validation record](docs/night-local-validation.md) describes exact package hashes and Cemu results from the original baseline. The [migration build record](docs/releases/client-v0.6.0.md) tracks the sanitized source candidate separately. **Reopening a saved world on physical Wii U remains a release blocker.** Earlier hardware observations and the Cemu save cycle are documented in the [hosted validation record](docs/hosted-validation.md).

## Licensing

`MCHorizonWiiU`'s own standalone code (`wiiu/`, `tools/`, `docs/`) and the pre-`59dff1a36bb` Horizon patch series (`69fab597a6f0e8a6ce524d38d1b73e599e343034`) are licensed under the [MIT license](LICENSE).

Post-`fb1135c6020` upstream Horizon nightlies—including `2026-11-20` (`0a875da91dbb0fdcb7ba8c42c11341aa229af51a`), `2026-12-20` (`c666da0ce8ba97d5542e9d321d40f9df10455e29`, Minecraft `26.3`), and `2026-12-23` (`02ad9d395efdaf57fb65793063ca027f51be1ee9`, Minecraft `26.4.1`)—are licensed under [LGPL-3.0-or-later](LICENSES/LGPL-3.0.txt) (see [GPL-3.0.txt](LICENSES/GPL-3.0.txt)) for the Horizon workspace portion.

## Development

[Contributing](CONTRIBUTING.md) · [Release catalog and signing](docs/catalog.md) · [GitHub migration](docs/migration.md) · [Third-party notices](THIRD_PARTY_NOTICES.md) · [MIT license](LICENSE) · [LGPL-3.0](LICENSES/LGPL-3.0.txt)

Minecraft, Nintendo Wii U and their associated content belong to their respective owners. MCHorizonWiiU is a community project.
