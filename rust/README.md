# APH Data Explorer (Rust app)

A native build of APH Data Explorer, written in Rust with [egui](https://github.com/emilk/egui). It does the same job as the script version in the project root (browse, search, preview and extract the files inside ESO's `.mnf` / `.dat` archives) as one executable, with no Python or PySide6 needed. The script version stays for anyone who prefers it.

## What it needs

EsoExtractData, Wine and Proton are **not bundled**. Install them yourself and link them in Menu > Settings > Engine:

- **EsoExtractData** by Dave Humphrey, from UESP: https://en.uesp.net/wiki/ESOMod:EsoExtractData
  Unpack the whole zip into any folder (`EsoExtractData.exe` needs the DLLs next to it, `oo2core_8_win64.dll` among them), then choose that folder in Settings. On first start the app also looks for it in your home folder and mounted drives.
- **Wine** or **Proton**. Settings > Engine > Run it with lists system Wine and every Proton build in your Steam libraries and `compatibilitytools.d`.
- **The Elder Scrolls Online**, live and PTS, found the same way as the script version.

Optional, from your system: `pw-cat`, `paplay` or `aplay` for sound previews; `zenity` or `kdialog` for the Choose… buttons (without them, type the paths in Settings).

## Start

```fish
./aph-data-explorer-linux-x64
./APH_Data_Explorer-x86_64.AppImage
```

The AppImage runs on most distros and the Steam Deck. Mark it executable first if your browser dropped the flag (`chmod +x`).

## Files it keeps

- `~/.config/aph-data-explorer/settings.json`: game folders, the EsoExtractData folder, the Wine/Proton choice, extracted folders, pins, theme and the last queue options. Separate from the script version's settings.
- `~/.cache/aph-data-explorer/tables-rs/`: each archive's file table, rebuilt when the `.mnf` changes.
- `~/.cache/aph-data-explorer/preview/`: fetched files for previews, shared with the script version.
- Wine prefixes: `~/.local/share/wineprefixes/esoextract` (Wine) and `esoextract-proton` (Proton), shared with the script version.

## Build it yourself

```sh
cargo build --release
```

The binary lands in `target/release/aph-data-explorer`. See `BUILD.md` for the AppImage.

## Third-party licenses

The app is built with open-source Rust crates, each under its own license. `THIRD-PARTY-LICENSES.md` lists every one with its license texts, and Menu > About > Licenses shows the same list. After changing dependencies, run `python3 packaging/third_party.py`; the build stops with that hint when the list no longer matches `Cargo.lock`.

## License

Copyright © 2026 @APHONlC. All rights reserved. Source-available, see `LICENSE.md` in the project root. You may read and build it; redistribution, sale or re-upload needs written permission.
