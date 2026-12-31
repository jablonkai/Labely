# AGENTS.md

How coding agents build and test Labely, and how AI agents drive it.

## Build and test

```sh
cargo xtask ci           # fmt, layers, i18n-check, clippy (default, all and no `pdf` feature), tests
cargo test -p labely-core          # the command engine
cargo test -p labely-core --test it api_version_matches_schema_hash   # one test, by name substring
cargo test -p labely-mcp           # MCP end to end (stdio and HTTP)
cargo test -p labely-studio        # egui_kittest UI tests; one: --test ui new_document_add_text_and_undo
cargo test -p labely-ffi           # FFI engine and native BLE path, on the simulator
cargo xtask bindings kotlin        # generate the UniFFI Kotlin sources into target/bindings
(cd mobile/android && ./gradlew :app:assembleDebug)   # Android app; -Plabely.abis=arm64-v8a is faster; see mobile/android/README.md
(cd mobile/android && ./gradlew :app:testDebugUnitTest)   # Robolectric tests on the host engine; one: --tests '*LabelListTest'
cargo xtask xcframework            # iOS XCFramework and Swift bindings, needed by the Swift tests; --debug is faster; see mobile/ios/README.md
(cd mobile/ios/LabelyFFI && swift test)              # Swift engine smoke tests (macOS slice)
(cd mobile/ios/LabelyKit && swift test)              # iOS shell logic on the engine (macOS)
(cd mobile/android && ./gradlew :app:lintDebug) && (cd mobile/ios && swiftlint lint --strict)  # Kotlin and Swift static analysis
cargo xtask package                # studio packages with cargo-packager (ADR-0038): app, dmg, MSI, AppImage, deb
dist build --artifacts=local --target <triple>   # CLI archive with dist
(cd mobile/android && ./gradlew :app:bundleRelease)   # Play bundle; a tag releases, see docs/releasing.md
LABELY_BLESS=1 cargo test -p labely-render --test it <test_fn> -- --exact   # rewrite the goldens of one test after an intended change
cargo xtask bless                  # rewrite every golden, also unchanged ones (byte churn in git)
cargo xtask schema-hash            # print the command-schema hash
```

CI also runs `cargo deny check licenses bans sources` and the Android and iOS builds and tests.

## Architecture

[docs/architecture.md](docs/architecture.md) has the details, [docs/adr/](docs/adr/README.md)
the decisions.

- **One engine.** `Session::execute(id, params)` in `labely-core` runs a registered command and
  returns a JSON envelope. The studio, CLI, MCP and the phones (through `LabelyEngine` in
  `crates/ffi`) all change documents this way.
- **Layers.** `protocol` (bytes, no I/O), `core` and `i18n` have no workspace dependencies.
  `render` depends on `core`; `transport` is a plain byte pipe with no protocol knowledge;
  `printers` joins them with drivers, model data (`crates/printers/models/*.json`) and
  simulators. `mcp` and `ffi` sit above, then `cli` and `studio`.
- **Services.** `core` only defines the `Renderer` and `DeviceHub` traits
  (`crates/core/src/services.rs`). `labely-printers` wires the real ones, `labely-testkit` fakes.
- **BLE.** Desktop uses btleplug. On the phones the native shell does BLE and passes it to the
  engine through UniFFI callbacks (ADR-0006).
- **Units.** The document model is in mm; only `labely-render` converts to dots.
- **No hardware needed.** Printer addresses `sim:<model>` (simulator) and `fake:<dir>` (writes
  PNGs) work everywhere a real address does.

## Rules

- **Lints.** `unwrap`, `expect`, `panic`, `todo` and `dbg!` are denied in every crate; tests may
  use the first three. `unsafe` is only allowed in `labely-ffi` and the studio's `mac_open_url.rs`
  and `mac_terminate.rs`.
- **Layers.** Dependencies follow `cargo xtask layers` (ADR-0003; `LAYERS` and `RESTRICTED` in
  `xtask/src/main.rs`). GUI crates may only be used by `labely-studio`, `btleplug` and
  `serialport` only by `labely-transport`, `rmcp` only by `labely-mcp`, `uniffi` only by
  `labely-ffi`, and `fluent-bundle` only by `labely-i18n`.
- **Clean room.** Protocol, driver and transport code is written from the specs in
  `docs/protocol.md`, `docs/protocol-languages.md` and `docs/printers.md`; update the spec before
  or with the code. Never copy vendor code, assets or strings, call vendor clouds, or touch
  licence and consumable-authenticity checks (ADR-0001).
- **`pdf` feature.** Code must build and pass tests without it (ADR-0053). `cargo xtask ci`
  checks this; a plain `cargo test` does not.
- **Commands.** Every document change is a command in `crates/core/src/commands/`,
  registered in `builtin_entries()` in `crates/core/src/registry.rs`. Error messages stay
  stable English for agents; frontends localise by error code (ADR-0009).
- **Schema changes.** A command schema change fails `api_version_matches_schema_hash`. When it
  does, bump `API_VERSION` in `crates/core/src/lib.rs` (once per release) and paste the new
  hash into `crates/core/tests/it/schema.rs`. Then refresh the insta snapshot with
  `INSTA_UPDATE=always cargo test -p labely-core`.
- **UI text.** Studio and CLI text goes in `crates/i18n/locales/<code>/*.ftl`. Android text
  goes in `mobile/android/app/src/main/res/values{,-<code>}/`. iOS text goes in the
  `mobile/ios/Labely/Labely/*.xcstrings` catalogs, and every `L("key")` must be in
  `Localizable.xcstrings` (ADR-0032). Every locale must have the same keys as English, which
  `cargo xtask i18n-check` checks. The locales, their style guides and how to add one are in
  [docs/i18n/README.md](docs/i18n/README.md).
- **File access.** A new command that reads or writes files must call `Ctx::check_path`
  (ADR-0012).
- **Mobile.** Screens follow `design/labely-mobile.figcraft`. UI features use existing commands,
  not new FFI methods, and land on both shells (ADR-0042).
- **Generated, never edit or commit.** `mobile/ios/LabelyFFI/LabelyFFIFFI.xcframework/`,
  `mobile/ios/LabelyFFI/Sources/LabelyFFI/LabelyFFI.swift` and the Kotlin bindings: change
  `crates/ffi` and regenerate.
- **`release.yml`.** dist generates it, but it carries hand-made fixes that `dist generate`
  overwrites. Follow [docs/releasing.md](docs/releasing.md) before you regenerate it.
- **Version.** `version` in `Cargo.toml` and `MARKETING_VERSION` in the Xcode project must match;
  an xtask test checks it.

## Drive Labely as an agent

Labely exposes the same command registry to every frontend. Pick one of these routes.

| Route | Use it when |
|---|---|
| MCP: `labely mcp` (stdio) | Use it from an MCP client such as Claude Code, Claude Desktop or Cursor. If the studio is running, it bridges to the studio, so the user sees every change live. Otherwise it runs headless. |
| CLI: `labely run` | Use it for one-off commands and scripts in a shell. |
| Watch folder: `labely watch` | Use it when another system can only write a data file. See [docs/automation.md](docs/automation.md). |
| HTTP: `POST /print` | Use it when another system can only call a URL; the studio serves it beside `/mcp`. |

MCP client config:

```json
{ "mcpServers": { "labely": { "command": "labely", "args": ["mcp"] } } }
```

- **Headless flags.** `--root DIR` (repeatable) is the directory the agent may read and write;
  the default is the current directory. Hidden files and directories below it and Labely's
  app-data directory are refused. `--allow-print` lets the agent print. `--headless`
  never bridges, and `--connect` only bridges. `--connection FILE` points at a different
  studio connection file.
- **Studio.** The studio serves MCP on `127.0.0.1:7878/mcp`. It requires the bearer token from
  `<app-data>/mcp-connection.json` and refuses non-local `Origin` and `Host` headers. Agents can
  print only while "Allow agents to print" is ticked, and read and write files only in the
  folders listed in Settings → Agents (default: `Documents/Labely`; `--agent-root DIR` replaces
  them for one run), with the same refusals as headless. `POST /print` on the same port has the
  same token, `Origin` and `Host` checks and print switch (ADR-0051).

Read next:
- [docs/agents/usage.md](docs/agents/usage.md): the workflow, envelopes and errors.
- [docs/agents/tools.md](docs/agents/tools.md): the MCP tools and the command catalogue.
- [docs/agents/batch-examples.md](docs/agents/batch-examples.md): ready-to-use batches.
- [docs/automation.md](docs/automation.md): the watch folder and `POST /print`.
