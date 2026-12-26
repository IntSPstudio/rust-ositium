<img width="2557" height="1439" alt="home_screen" src="https://github.com/user-attachments/assets/4ade1009-f9c5-4639-ab12-82608bf7c440" />

A Markdown notebook for Windows and Linux. Write offline in a local SQLite library, capture a thought without leaving the page, or connect to an existing 1NT database account.

**0.1.0 preview** · [User guide](docs/guide.md) · [Server compatibility](docs/compatibility.md) · [Release notes](docs/releases.md)

## Choose a workspace

| | Local | Server |
| --- | --- | --- |
| Get started | Open **Local** and select **Personal** | Enter a 1ntdb web address and sign in |
| Notebook storage | SQLite on this device | Your account on the server |
| Quick capture | Local Logger | Server journal |
| Offline access | Saved notes and archived photos | Requires a connection |
| Page recovery and news archive | Available | Unavailable in this preview |

The two libraries are independent. Ositium never automatically uploads local notes or synchronizes them with a server.

## Write, capture and archive

- **Write in Markdown.** Open a page in preview, switch to source editing or use **Split** to see both views in a wide window. Changes save automatically after 900 ms of inactivity.
- **Capture a quick note.** Press **+QS** in the top bar, type your note and press **Ctrl+Enter**. Open **Logger** to see the newest entries first.
- **Keep an article for later.** Enable **News to Markdown** in **Local → Settings → Plugins**. Review the extracted text, photos and source details before saving a page or exporting a Markdown file.
- **Recover a page.** Open **Settings → Notebooks → Deleted pages** to restore a local page and its saved images.

Local notebooks work without an account. The database is unencrypted. See [saving and backups](docs/guide.md#saving-and-backups) for file locations and upgrade behavior.

## Run from source

Ositium uses Rust, Tauri 2, TypeScript, Vite and SQLite. Install Node.js 24 or newer with npm, stable Rust and the native tools for your platform.

| Platform | Build prerequisites |
| --- | --- |
| Windows x64 | MSVC Rust toolchain, Visual Studio Build Tools with Desktop development with C++, Windows SDK and Microsoft Edge WebView2 Runtime |
| Ubuntu 24.04 x86-64 | GCC, WebKitGTK 4.1, GTK 3, OpenSSL and related development libraries |

<details>
<summary>Ubuntu 24.04 system packages</summary>

```sh
sudo apt update
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev \
  libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf xdg-utils
```

</details>

From the repository root, install the locked frontend dependencies and launch the app.

```sh
npm ci
npm start
```

In Windows PowerShell, use `npm.cmd` if script execution is restricted. The start script builds the interface before launching the Rust app. SQLite is bundled. You can use the local workspace without running any separate services.

## Check a change

```sh
npm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

Run the commands in this order on a fresh checkout. The first builds the frontend assets required by Tauri and tests the UI with a mock desktop bridge. The second tests SQLite migrations, saving, photo storage and the server connector against a loopback test service. The default tests use disposable data and skip live article downloads.

## Project layout

| Path | Contents |
| --- | --- |
| [src](src/) | Workspace navigation, editor, Markdown preview, Logger and connection settings |
| [src-tauri/src](src-tauri/src/) | Rust commands, SQLite storage, article extraction and 1ntdb client |
| [src-tauri/migrations](src-tauri/migrations/) | Versioned local database schema |
| [tests](tests/) | Frontend integration tests |
| [docs](docs/) | User guide, server protocol and release notes |

## Preview limits

The server connector supports Markdown pages. Spreadsheet pages appear in the list but cannot be edited. The news archive handles publicly accessible articles and can miss content loaded by scripts. Check the preview and photo count before relying on an offline copy.

Build outputs and packaged binaries are kept outside Git. See [release notes](docs/releases.md) for package formats and build instructions.
