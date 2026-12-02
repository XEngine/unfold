<img src="assets/icon.svg" width="64" height="64" alt="">

# Unfold

A Windows archive app in Rust with a custom GPUI interface and the 7-Zip engine.
Open an archive to extract it into a same-named folder beside it. Existing folders
are preserved; another extraction creates `photos (2)` instead of overwriting.

## Install

Download the installer from [GitHub Releases](https://github.com/XEngine/unfold/releases/latest),
or run a local `dist/Unfold-Setup-0.6.1-x64.exe`. The per-user installer bundles 7-Zip, adds a
Start menu shortcut, registers archive types, and offers a desktop shortcut.
Requires Windows 10 1809 or newer, x64 compatibility, and graphics support for
GPUI. No administrator access or separate 7-Zip installation is needed.
Uninstall from Windows Installed Apps or the Start menu. The installer is unsigned.

## Settings

Open Unfold from the Start menu, launch it without arguments, or use `--settings`.

- **General:** show extraction in Explorer (on by default), recycle originals
  after extraction (off by default), close progress dialogs on completion (on by
  default), and optionally open the finished folder when using dialog mode.
- **File types:** select from 65 extensions individually or using Select all,
  Common types, and Clear. **Choose Unfold as default** saves and registers your
  selection, then opens Windows Settings where you must confirm Unfold as the
  default. The page reports current ZIP/7z/RAR handlers; **Refresh defaults** updates
  them after making changes in Windows. Windows controls the final choice; Unfold never
  modifies protected UserChoice hashes. Clearing a type removes advertised support
  but does not select another app as the Windows default.
- **Explorer:** toggle context menus and choose Fast, Balanced, or Smallest compression.
- **Updates:** enable automatic updates (on by default), check immediately, and
  install an available update or open the release download page.

Preferences live in `HKCU\Software\Unfold\Settings`, apply to new operations after
saving, and are kept on uninstall.
Upgrading the earlier ZIP app preserves its preferences and existing archive
ProgID, while replacing the executable, shortcuts, and visible branding with Unfold.

## Explorer actions

On Windows 11, right-click a file or folder for the **Unfold** submenu, with
**Compress to ZIP**, **Compress to 7z**, and **Extract with Unfold** for supported
archives. Classic entries also remain under **Show more options**. These actions accept
one file or folder; put multiple items into a folder to pack them together.
Archives are written beside the source with numbered names on collision. Source
files are always kept. Selected archive types also get **Extract with Unfold**.

The modern menu uses a small Rust `IExplorerCommand` COM DLL and an external-location
identity package. The DLL only resolves selections and launches Unfold; it does not
read or extract archives inside Explorer. The Explorer toggle hides both menu styles.

For this **unsigned local build**, Windows Developer Mode must be enabled before
installing, or before choosing **Explorer > Enable Windows 11 menu** in settings.
The app never enables Developer Mode, changes certificate trust, or restarts Explorer.
If registration is unavailable, the classic actions continue working and settings
shows the reason. Reopen Explorer windows if an old menu remains cached.

For public distribution, build and sign `Unfold.ExplorerIntegration.msix` from
`shell-extension/AppxManifest.xml` with a matching trusted publisher certificate,
and place it in the packaged `shell-identity` directory before compiling the
installer. A signed identity installs normally without Developer Mode. The unsigned
development identity is for local testing, not a substitute for a signed release.
Uninstall unregisters the identity package before deleting its external binaries.

## Automatic updates and releases

Install 0.6.0 or newer once to receive future updates. Older builds have no updater.
Installed copies check the public `XEngine/unfold` GitHub Releases feed when the app
runs, at most once a day. Network/asset failures retry after an hour. Drafts,
prereleases, equal versions, and older versions are ignored. Development/portable
copies can check manually and open the download page; they never replace an
installed copy automatically.

The background worker downloads the exact x64 installer attached to a newer stable
release. Its repository URL, declared size, and GitHub-provided SHA-256 digest are
checked before installation, including a second hash check before execution.
It runs from a cached copy outside the installation, waits until all installed
Unfold windows and extraction/compression operations close, then runs the per-user
installer silently. It never force-closes operations or restarts Windows.
Preferences, Windows default choices, and registration identities are retained.
Turning automatic updates off cancels an automatic update waiting to install.
No scheduled task or Windows service is installed.

Update status appears in Settings > Updates. Logs and downloads live in
`%LOCALAPPDATA%\Unfold\Updates`; diagnostics live in
`HKCU\Software\Unfold\Updater`. Installers remain unsigned: SHA-256 verifies the
download against GitHub metadata and does not replace publisher code signing.

The [Windows build workflow](.github/workflows/windows.yml) tests and builds an
unsigned installer on branch pushes and pull requests, using the compiler pinned
in `rust-toolchain.toml`. Download development installers from its artifacts.
Pushing a `v<version>` tag or publishing a matching GitHub Release starts a
separate [publisher](.github/workflows/release.yml). It reuses the successful
branch/manual build for that exact commit, waits if that build is running, and
attaches its installer and `SHA256SUMS.txt` without invoking Rust again. PR builds,
failed builds, artifacts for other commits, and expired artifacts are rejected.
The tag must match Cargo's stable `major.minor.patch` version. A tag-created
release stays a draft until the build and asset upload succeed. Published stable
releases become the update channel; branch build artifacts do not.

If a tag has no successful branch build or its artifact has expired, run
**Windows build** manually at that tag, then rerun the publisher. The publisher's
manual **dry_run** option validates artifact selection, download, checksum, and
installer version without changing a release.

Build caches restore the latest compatible compiler/dependency state and save a
new snapshot per commit. Release builds use ThinLTO to reduce optimization/link
cost. A cold GPUI/dependency build is still substantially slower than a cached
build. These changes do not remove lint or test checks.

To prepare and publish the next release from a clean, committed working tree:

```powershell
.\scripts\release.ps1 -Version 0.6.2
```

The script updates package/resource/documentation versions, validates the project,
commits, tags, and pushes. Alternatively update the version files and Cargo.lock,
commit and push, then create the matching tag or release in GitHub. Normal pushes
build installers without automatically publishing a stable release.

## Progress and removal

By default, extraction opens the destination in File Explorer while 7-Zip writes
files into it. Explorer stays open after completion. The folder uses Details view,
no grouping, and an empty sort-column list so arriving files stay in arrival order.
Explorer does not offer an API to draw third-party progress bars beside file rows.
Overall progress appears on the Explorer taskbar button. Navigating away stops
updates to that window; closing Explorer does not cancel extraction. Password
requests and errors still open Unfold's dialog. If Explorer cannot be attached,
Unfold falls back to its progress dialog. No global Explorer preferences change.

Turn off **Show extraction in File Explorer** to use the titlebar-free dialog.
Compression and `--test-dialog` continue to use it. The dialog shows the archive,
destination, percentage, current file,
elapsed time, and Cancel. Drag the heading or icon to move it. Closing or canceling
stops the engine and keeps partial output. Successful real operations auto-close
unless disabled. Errors and cancellations stay open.

Optional archive removal runs only after successful, uncanceled extraction.
Changed archives and split volumes are kept. Windows handles recycling and may
request confirmation, especially on drives without a Recycle Bin. Warnings,
extraction errors, and password failures never remove the original.

Encrypted archives prompt inside the dialog. Type or paste with Ctrl+V, then press
Enter. Passwords are masked and not saved. Retries use fresh destinations when an
attempt left partial output. The password control supports Unicode and IME input,
cursor movement, mouse/keyboard selection, paste, undo/redo, Home/End, and
grapheme-aware deletion. It scrolls horizontally for long passwords. Copy is
disabled so passwords are not placed on the clipboard. Passwords are passed to
7-Zip as child-process arguments.

### Experimental inline progress prototype

After `cargo build --release`, run:

```powershell
.\target\release\unfold.exe --test-explorer-progress
```

This opens a real Explorer Details window with three disposable sample files and
an **Extraction (prototype)** column. Simulated percentages update beside each
file, then change to **Done**. This experiment is not connected to real archive
extraction. The normal extraction flow still uses taskbar progress.

The column temporarily reuses `System.Comment` in that folder's view, with a
custom heading. It uses the deprecated `IFolderView2::SetViewProperty` API; no
property handler is registered and no file properties are written. Samples and a
native readback report are kept under `%TEMP%\Unfold\ExplorerInlinePrototype`.
The prototype verifies that the samples' stored comment properties remain empty
and their contents remain unchanged. Close its Explorer window when finished.

`scripts/test-inline-progress.ps1` verifies changing percentages and final Done
values using Windows UI Automation against actual Explorer cells, then closes
its own fixture window. The native test is also available explicitly:
`cargo test explorer::prototype::tests::inline_status_probe -- --ignored --nocapture`.

Preview dummy progress without extracting or writing files:

```powershell
.\target\release\unfold.exe --test-dialog
```

The demo finishes after about 12 seconds and always stays open.

## Build

Install Rust's MSVC toolchain and Windows build tools. For development, install
7-Zip or set `UNFOLD_7ZIP` to the full path of `7z.exe` (`ZIP_7ZIP` remains a legacy alias).

```powershell
cargo run -- --settings
cargo run -- --test-dialog
cargo build --release
.\target\release\unfold.exe 'C:\Downloads\photos.rar'
.\target\release\unfold.exe --compress-zip 'C:\Downloads\photos'
.\target\release\unfold.exe --compress-7z 'C:\Downloads\photos'
```

Build the installer with [Inno Setup 6 or 7](https://jrsoftware.org/isdl.php) and
an x64 [7-Zip](https://www.7-zip.org/) installation:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1
# Optional: -InnoCompiler 'C:\path\ISCC.exe' -SevenZipDirectory 'C:\path\7-Zip'
```

The script builds the Rust workspace, packages the shell DLL/identity, `7z.exe`,
`7z.dll`, and `License.txt`, and writes
the installer to `dist`. It does not download dependencies. Installation uses
`unfold.exe --register`; uninstall uses `--unregister` to remove only Unfold's entries.
Legacy developer scripts in `scripts` rely on an installed 7-Zip.

Run `cargo test` and `cargo clippy -- -D warnings`. Tests cover isolated registry
settings and cleanup, real extraction and encryption, compression collisions,
and deletion guards. Engine tests skip when 7-Zip isn't installed.
Run `cargo test --workspace` and `cargo clippy --workspace -- -D warnings` to also
cover the shell extension. `cargo run -p unfold-shell --example smoke -- <install-dir>
--registered` exercises actual packaged COM activation and command invocation.
`scripts/test-modern-menu.ps1 -Directory <install-dir>` checks the real Windows 11
menu with UI Automation; it opens and closes a fixture Explorer window.

Release checks:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test-release.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test-password.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test-explorer.ps1
cargo test explorer::tests::explorer_details_view_without_grouping -- --ignored
```

`test-release.ps1` backs up this project's developer registry entries, exercises
real clean installation, reinstall, legacy ZIP-to-Unfold upgrade, Explorer verbs,
and uninstallation, then restores those entries and preferences. It refuses an
existing installed copy: use a clean Windows account for installed-app validation.
Keep `dist/Zip-Setup-0.2.0-x64.exe` as the legacy fixture. Reports and logs go under
`target/installer-validation-*`. The password test opens its own encrypted fixture
and sends native Windows keyboard input; it checks focus before sending anything.
The Explorer test checks live file arrival without the normal dialog, fast batch
extraction, the folder remaining open, and visible error handling. The explicit
native view test checks arrival order, zero sort columns, no grouping, Details view,
and taskbar API calls. These tests open their own Explorer fixture windows and
close them afterward; the extraction tests leave fixture files under `target`.

The icon source is `assets/icon.svg`, with a checked-in multi-resolution ICO.
Regenerate the ICO using `python scripts/generate-icon.py` with Pillow installed.
`build.rs` embeds the icon, DPI/long-path manifest, product name, and version data.
This release is deliberately unsigned; no trusted signing certificate is bundled.

## Formats and limits

Extraction accepts anything supported by the installed or bundled 7-Zip.
Extension selection only controls Windows registration. See [7-Zip's formats](https://www.7-zip.org/).
Extension definitions live in `src/settings.rs`.

- Archive directory structure is retained, including existing top-level folders.
- Compressed TAR files and aliases such as `.tgz`, `.tbz2`, and `.txz` automatically
  decompress and unpack into one destination. The intermediate TAR is removed
  only after both steps succeed. Failure or cancellation keeps the original.
- Open the first volume of a split archive with the other parts alongside it.
- Duplicate archive members are automatically renamed by 7-Zip.
- No pause feature yet.

Credits and the 7-Zip source link are in `THIRD-PARTY-NOTICES.txt`.
