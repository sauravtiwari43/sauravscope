# SauravScope for Android

See what fills your phone. SauravScope draws storage as a map: the bigger the block, the more space it takes. It is the Android companion to [SauravScope for Windows and the Mac](../README.md).

Needs Android 8.0 or newer.

## Install

Copy `SauravScope-<version>.apk` to the phone and open it. Android asks once to allow installs from the app you opened it with, and Play Protect may ask to check an app it has not seen before.

On first start, allow **all files access**. A scan reads names, sizes and dates. File contents are read only when you search for duplicates. The app has no internet permission.

To see how much each installed app takes, also turn on **usage access** from the home screen. This is optional.

## Use

| Do this | To |
|---|---|
| Tap a block | Select it and see details |
| Tap the selected block again | Zoom in |
| Spread two fingers | Zoom into the folder under them |
| Pinch, or press Back | Go up one folder |
| Tap a name in the path | Jump to that folder |

The **Largest** tab lists the biggest items in the current folder and **Types** adds them up by kind.

### Tools

The **Tools** tab is ready once a scan has finished. It works on the open folder.

- **Duplicate files** compares contents and lists files of 100 KB or more that are stored more than once. **Select extra copies** keeps the oldest. One copy always stays.
- **Clean-up ideas** lists old downloads, installers, temporary files and large files unchanged for a year. Nothing is selected for you.
- **What changed** compares with an earlier scan of the same place. The app keeps folder sizes and files of 1 MB or more from up to 12 scans, in its own private storage. Settings can turn this off or forget them.
- **Save as spreadsheet** writes a CSV list of the open folder, or of what matches the filter.

### Search and filters

Type in the search bar, or use the filter button. Combine as many as you like.

| Example | Finds |
|---|---|
| `holiday` | Names containing the word, or anything in such a folder |
| `*.mp4` or `.mp4` | One extension |
| `type:video` | A kind: video, image, audio, document, archive, app, code, system |
| `>100mb`, `<1gb` | Sizes |
| `older:1y`, `newer:7d` | Last changed (h, d, w, m for months, y) |
| `-backup` | Leaves matches out |

### Bin

Removed files go to SauravScope's own bin, after a confirmation, and can be put back. Nothing is deleted for good, and no space is freed, until you empty the bin, which asks again. The bin is the hidden folder `.SauravScopeBin` on each storage. **Empty or restore it before uninstalling**, because the files stay in that folder.

Folders Android relies on, such as `DCIM` and `Android`, cannot be removed; their contents can.

## What the numbers mean

- Sizes are space on disk. Settings can switch to file size.
- Android hides `Android/data` and `Android/obb` from every app. They are listed under "not read". With usage access on, their size is counted under each app instead.
- The Types tab says how much more is in use by Android itself.
- Links are never followed.

## Build

Open the folder in Android Studio, or with JDK 21 or newer:

```
gradlew testDebugUnitTest assembleRelease
```

The APK is at `app/build/outputs/apk/release/app-release.apk`.

To sign with your own release key, create `keystore.properties` next to this file. It is ignored by git; never publish it or the key. To keep it elsewhere, add `-PsigningFile=<path>` to the build command.

```
file=C:/path/to/release.jks
password=...
alias=...
```

Without it the build uses your computer's debug key. Android only installs an update over an app signed with the same key, so choose the release key before you share the first version.

Google Play allows all files access only for some kinds of app and asks for a declaration. Sharing the APK on GitHub needs no approval.

## Code

| Path | What it does |
|---|---|
| `core/` | Tree, scanner, filters, layout, bin and tools. Plain Kotlin, covered by the unit tests |
| `Storage.kt` | Android's file, volume and app-size calls |
| `Model.kt` | App state |
| `ui/` | Screens and the animated map |

Libraries and licences are in `app/src/main/assets/THIRD-PARTY-LICENSES.txt`, which is also inside the APK.

## License

[MIT](../LICENSE), like the rest of SauravScope.
