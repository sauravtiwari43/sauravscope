# SauravScope

A live map of what fills your disk, for Windows 10 and 11, Macs with macOS 11 or later, and Android 8 or later. Pick a drive or folder and watch blocks appear as it is scanned: the bigger the block, the more space it takes.

## Download

Get the latest files from the [Releases page](https://github.com/sauravtiwari43/sauravscope/releases/latest):

| System | Install | Portable |
| --- | --- | --- |
| Windows | `SauravScope-Setup-<version>.exe` | `SauravScope-<version>-portable.zip` |
| Mac | `SauravScope-<version>-macos.dmg` | `SauravScope-<version>-macos-portable.zip` |
| Android | `SauravScope-<version>.apk` | |

Version 0.3.0 for the Mac is still being tested. Until it is added, Mac users can take [0.2.0](https://github.com/sauravtiwari43/sauravscope/releases/tag/v0.2.0).

The Android app has its own code and guide in [`android/`](android/README.md). The rest of this page is about Windows and the Mac.

## Install on Windows

Download `SauravScope-Setup-<version>.exe` and run it. It installs for your account without an administrator prompt, adds a Start menu entry, and can be removed from Windows Settings.

Prefer no installer? Unpack `SauravScope-<version>-portable.zip` and run `sauravscope.exe`. It needs no other files.

The downloads are not code-signed, so Windows SmartScreen may warn about an unknown publisher the first time. `SHA256SUMS.txt` lists checksums to compare.

To start scanning a folder straight away, drop it on the window or pass it on the command line:

```
sauravscope.exe "D:\Photos"
```

## Install on a Mac

Open `SauravScope-<version>-macos.dmg` and drag SauravScope to Applications. The same app runs on Apple and Intel Macs. The portable zip holds the same app; unpack it and run it from any folder.

The app is not notarised by Apple, so macOS blocks it the first time. Try to open it once, then go to System Settings, Privacy & Security, and choose Open Anyway.

macOS keeps some folders private. To count them too, turn on Full Disk Access for SauravScope in System Settings, Privacy & Security, then open the app again. Without it, those folders are listed as not read.

## Build on Windows

You need Rust 1.95 or later and, for the GNU toolchain, MinGW-w64 (`gcc` and `windres`) on your PATH.

```
cargo build --release
cargo test --release
```

The app is then at `target\release\sauravscope.exe`. To make the installer and portable zip in `dist`, install Python 3 and [Inno Setup 6](https://jrsoftware.org/isinfo.php), then run:

```
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

One test deletes a temp file it has just made, checks that it reached the Recycle Bin, then removes that entry.

## Build for the Mac

On GitHub, `.github/workflows/macos.yml` runs the tests on an Apple and an Intel Mac, builds the disk image and takes pictures of the app. Open the Actions tab, choose the latest macOS run and download the results under Artifacts.

On a Mac with Rust and Xcode's command line tools, do the same yourself:

```
cargo test --release
bash installer/macos/build.sh
```

The disk image is then in `dist`. Set `SIGN_IDENTITY` to sign with an Apple Developer certificate.

## Features

- **Live treemap.** Folders nest inside folders. Items too small to draw are merged into one "small items" block, so the picture always adds up.
- **Animated zoom and layout.** Follows the "Animation effects" setting in Windows or "Reduce motion" on a Mac, or choose Full or Reduced in Settings.
- **Nine looks.** Classic, Acrylic glass, Tinted glass, Aurora, Neon, Ocean, Sunset, Forest and Pastel, with a slider for how much shows through the glass. A colour-blind friendly option works with all of them.
- **Colours that mean something.** Colour the map by file type, by main folder, or by age.
- **Your font.** The system's own, Inter, Roboto, Open Sans, Poppins or Montserrat.
- **More or fewer subfolders.** The - and + buttons change how deep the map goes. The path under the mouse lights up as you move.
- **Pictures as thumbnails**, if you turn it on. Online-only photos are never downloaded for it.
- **Find any file from any app.** Choose a shortcut in Settings, press it anywhere, type part of a name, and show the file in Explorer or Finder.
- **Search and filters.** By name, extension, type, size, age and online-only status. The map, totals and side panel all follow the filter.
- **Side panel.** Details of the selected item, file types (click one to filter), and the 100 largest files.
- **Duplicate files.** Compares contents, not just names. Choose copies yourself or select all but the oldest; one copy always stays.
- **Clean-up ideas.** Old downloads, installers, temporary files and large files unchanged for a year. Nothing is selected for you.
- **What changed.** Compares with an earlier scan of the same place and shows where space was used or freed.
- **Save as spreadsheet.** A CSV list of everything in the open folder, or of what matches the filter, for Excel and other apps.
- **Space on disk or file size.** Compressed, sparse and online-only files can take far less space than their size.
- **Safe deleting.** Items go to the Recycle Bin or Trash, after asking. If one cannot go there, nothing is deleted. "Delete permanently" is a separate choice in the right-click menu and always asks. Folders the system needs are protected from both.
- **Drag files out** to a folder or another app. They are copied, never moved.
- **Low space warnings**, if you turn them on: an icon in the tray or menu bar watches your drives and tells you which folder grew.
- **Updates from inside the app.** Settings, Check for updates.
- **Dark and light**, following the system by default.

The four tools are under the wrench button, once a scan has finished.

### Filter examples

| Type this | To see |
| --- | --- |
| `holiday` | files with that word in their name, or in the name of a folder around them |
| `*.mp4` or `.mp4` or `ext:mp4,mkv` | files with that extension |
| `img_*.j?g` | names that fit a pattern |
| `>100mb`, `<1gb` | files over or under a size |
| `older:1y`, `newer:7d` | by last change: `h`, `d`, `w`, `m` (months), `y` |
| `type:video` | a type: `video`, `archive`, `image`, `document`, `audio`, `code`, `app`, `system`, `other` |
| `is:online`, `is:local` | online-only files, or files stored on this computer |
| `-backup` | leave out matches; `"two words"` keeps spaces |

Conditions combine: `type:video >1gb older:1y`.

## Search from any app

Turn on "Search files from any app" in Settings and choose the shortcut. SauravScope then keeps a small icon in the tray or menu bar, and a list of file names so that answers come at once. The list stays on this computer and is refreshed quietly from time to time.

In the search window: Enter shows the file in Explorer or Finder, Ctrl+Enter opens it, Ctrl+C copies its path, Delete moves it to the Recycle Bin after asking, Esc closes the window. The filters above work here too, such as `trip .mp4 >100mb`.

## Scan from Explorer or Finder

- **Windows:** turn on "Scan with SauravScope" in Settings, then right-click a folder or drive. On Windows 11 it is under "Show more options".
- **Mac:** right-click a folder, then Services, "Scan with SauravScope". If it is missing, turn it on in System Settings, Keyboard, Keyboard Shortcuts, Services.

## Updates and privacy

SauravScope contacts the internet only when you press Check for updates. It then asks GitHub for the latest release, shows what is new, and downloads it if you agree. The download must match the checksum GitHub lists, or it is thrown away. Nothing about you or your files is sent.

## Shortcuts

| Keys | Action |
| --- | --- |
| Click, double-click | Select, zoom in |
| Arrow keys | Move between blocks |
| Enter | Zoom into the selected folder |
| Backspace or Alt+Up | Up one folder |
| Alt+Left, Alt+Right, or mouse side buttons | Back and forward |
| Home | Back to the scanned folder |
| Ctrl+F or / | Search or filter |
| Esc | Clear the search, stop the scan, or deselect |
| M | Switch between space on disk and file size |
| Ctrl+Enter | Open the selected item |
| Ctrl+E | Show it in Explorer |
| Ctrl+C | Copy its path |
| Delete | Move it to the Recycle Bin, after asking |
| Shift+Delete | Delete it permanently, after asking |
| F5 | Scan again |
| Ctrl+B | Show or hide the side panel |
| Ctrl+O | Choose a folder |
| Ctrl+S | Save as spreadsheet |
| F1 | List of shortcuts |

On a Mac, use Cmd in place of Ctrl. These differ:

| Keys | Action |
| --- | --- |
| Cmd+Up | Up one folder |
| Cmd+[, Cmd+] | Back and forward |
| Cmd+Backspace | Move it to the Trash, after asking |
| Cmd+R | Scan again |
| Cmd+/ | List of shortcuts |

## How it counts

- **Links.** Junctions, symlinks and mounted drives are shown but never followed, so there are no loops and nothing is counted twice.
- **Hard links.** A file with several names is counted once, under whichever name is found first.
- **Online-only files.** Files are never opened during a scan, so OneDrive and iCloud download nothing. Only the duplicate search reads contents, and it skips online-only files. SauravScope also refuses to open or delete online-only files.
- **Folders without permission** are listed under "folders not read" in the status bar. Their contents are missing from the totals.

- **Duplicates.** Files under 100 KB, hard links, and folders that belong to apps or the system are left out. Just before a copy is moved, SauravScope checks that it and a remaining copy are unchanged.
- **Scan history.** Each finished scan saves folder sizes and files of 1 MB or more in the `history` folder next to the preferences, up to 12 per place. It never leaves the computer. Settings can turn it off or forget it.
- **Mac startup disk.** macOS shows two volumes as one disk. Each file is counted once, and other disks are not entered.

Known limits: extra data streams and the file system's own records are not counted, and files compressed with CompactOS show their uncompressed size. On a Mac, copies that share storage (APFS clones) each count in full, so removing one may free little, and snapshots are not counted.

## Code

| File | Role |
| --- | --- |
| `src/scan.rs`, `src/scan/` | Parallel folder reading, with one reader per system |
| `src/tree.rs` | Compact file tree |
| `src/analysis.rs`, `src/filter.rs` | Filters, totals, largest files |
| `src/dupes.rs`, `src/cleanup.rs`, `src/history.rs`, `src/export.rs` | Duplicates, clean-up ideas, earlier scans, spreadsheet |
| `src/layout.rs` | Treemap geometry |
| `src/map.rs`, `src/theme.rs`, `src/paint.rs`, `src/pictures.rs` | Drawing and animation, looks, what colours mean, thumbnails |
| `src/finder.rs`, `src/index.rs`, `src/shortcut.rs` | Search from any app |
| `src/background.rs`, `src/background/`, `src/watch.rs` | Tray or menu bar icon, low space warnings |
| `src/update.rs` | Finding, checking and installing updates |
| `src/app.rs`, `src/app/`, `src/home.rs` | Window, panels, input |
| `src/os.rs`, `src/os/` | Drives, file manager, Recycle Bin or Trash, per system |
| `src/tour.rs` | Scripted interface checks, only with `--features tour` |
| `installer/` | Windows setup, Mac disk image and licence collection |
| `assets/make_icon_font.py` | Draws the icons used where Windows' icon font is missing |

The interface uses [egui](https://github.com/emilk/egui): pure Rust, drawn on the GPU, with full control of every frame, which suits thousands of moving blocks. Preferences are stored in `%APPDATA%\SauravScope\settings.txt`, or `~/Library/Application Support/SauravScope/settings.txt` on a Mac.

## License

SauravScope, including the Android app, is free to use, change and share under the [MIT License](LICENSE). The libraries and fonts it includes keep their own licences, listed in `THIRD-PARTY-LICENSES.txt`.
