# Ositium releases

## 0.1.0 · Desktop preview

This preview includes local SQLite notebooks, Markdown editing, split preview, quick capture, Logger, local page recovery and an optional 1nt database connection. News to Markdown saves articles with available photos for offline reading. See the [user guide](guide.md) for setup, backups and known limits.

| System | Package | How to start |
| --- | --- | --- |
| Windows x64 | ZIP | Extract the archive and run `Ositium.exe`. Requires WebView2 Runtime. |
| Ubuntu 24.04 amd64 | DEB | Install with APT and open Ositium from the application menu. |
| Compatible Linux x86-64 desktops | TAR.GZ | Extract and run `./ositium`. Requires compatible GTK 3, WebKitGTK 4.1, OpenSSL 3 and glibc libraries. |

These packages are unsigned. The source repository excludes generated binaries. Package descriptions here do not imply that downloads are available.

## Build a native executable

Follow the [platform prerequisites](../README.md#run-from-source). Run the following commands on the target operating system from a clean checkout.

```sh
npm ci
npm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo build --release --locked --features tauri/custom-protocol --manifest-path src-tauri/Cargo.toml
```

The frontend tests build the assets that Tauri embeds. Cargo writes the optimized executable to `src-tauri/target/release/ositium.exe` on Windows or `src-tauri/target/release/ositium` on Linux. Creating a ZIP, DEB or TAR.GZ is a separate packaging step.

## Verify a package

Keep one local folder per version, such as `release/0.1.0/`. Include platform packages, third-party notices, use and installation instructions, release notes, build details and a `SHA256SUMS` manifest. Keep earlier releases intact.

- Match the application version across the npm package, Cargo manifest and Tauri configuration.
- Test the native build on each target platform. Check its architecture, embedded interface, shared libraries and executable permissions.
- Inspect the package contents for local paths, private configuration, credentials and workspace data.
- Generate checksums from the final files and verify them after copying the release folder.
