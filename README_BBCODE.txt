[SIZE="5"][COLOR="SeaGreen"]APH Data Explorer[/COLOR] for [COLOR="RoyalBlue"]Linux[/COLOR][/SIZE]

[i]Browse, search, preview and extract the files inside The Elder Scrolls Online's game archives (.mnf / .dat) on Linux.[/i]

The archives are read by UESP's [b]EsoExtractData[/b], a Windows program that runs here under Wine or Steam's Proton. This app is the window around it: it reads the archives' file tables, shows them as folders, previews files, and turns what you pick into EsoExtractData runs. EsoExtractData is [b]not included[/b]; you download it yourself [COLOR="Gray"][i](below)[/i][/COLOR].

[SIZE="4"][COLOR="Orange"]Requirements[/COLOR][/SIZE]
[LIST]
[*] [b]Linux[/b] with Python 3, [b]PySide6[/b] and [b]Pillow[/b].
Arch / CachyOS / Manjaro: [COLOR="Plum"]sudo pacman -S pyside6 python-pillow[/COLOR]
Any distribution: [COLOR="Plum"]pip install --user PySide6 Pillow[/COLOR]
[*] [b]Wine[/b] or [b]Proton[/b]. Either one works; the app finds them on its own.
Arch / CachyOS / Manjaro: [COLOR="Plum"]sudo pacman -S wine[/COLOR]
Debian / Ubuntu / Mint: [COLOR="Plum"]sudo apt install wine[/COLOR]
Fedora: [COLOR="Plum"]sudo dnf install wine[/COLOR]
openSUSE: [COLOR="Plum"]sudo zypper install wine[/COLOR]
Or install any Proton version in Steam [COLOR="Gray"][i](Library > Tools)[/i][/COLOR]. Proton builds in your Steam libraries and in [COLOR="Plum"]compatibilitytools.d[/COLOR] [COLOR="Gray"][i](GE-Proton and others)[/i][/COLOR] are listed under Menu > Settings.
[*] [b]EsoExtractData[/b] by Dave Humphrey, from [URL="https://en.uesp.net/wiki/ESOMod:EsoExtractData"][color=cyan]UESP[/color][/URL]. Unpack the whole zip into any folder. [COLOR="Plum"]EsoExtractData.exe[/COLOR] needs the DLLs next to it, [COLOR="Plum"]oo2core_8_win64.dll[/COLOR] among them.
[*] [b]The Elder Scrolls Online[/b], live and PTS. Any of these is picked up: Steam, native, Flatpak or Snap, with the game in any Steam library on any drive; a Wine or Proton prefix [COLOR="Gray"][i](~/.wine, ~/Games, Steam's compatdata, Lutris, Heroic, Bottles)[/i][/COLOR]; a folder under /mnt, /media or /run/media; any game folder you add by hand.
[/LIST]

On first start the app looks for the game, Wine/Proton, EsoExtractData and any folder of already-extracted files on its own [COLOR="Gray"][i](EsoExtractData and extracted folders take up to ten seconds; it searches your home folder and mounted drives)[/i][/COLOR]. If something is still missing, it opens on a setup page that says what it is, how to install it, and has buttons to choose the EsoExtractData folder, open the UESP page, or add a game folder. Menu > Settings has Search and Find installs buttons to look again.

[SIZE="3"][COLOR="DarkOrchid"]Demos[/COLOR][/SIZE]

[b]Linux[/b]
[SPOILER]
[b]Browsing and previewing[/b]
[IMG]https://raw.githubusercontent.com/MPHONlC/APH-DataExplorer/main/.github/assets/APH-DATA-EXPLORER-PREVIEW.gif[/IMG]

[b]Saving and audio preview[/b]
[IMG]https://raw.githubusercontent.com/MPHONlC/APH-DataExplorer/main/.github/assets/APH-DATA-EXPLORER-SAVE%26AUDIO-PREVIEW.gif[/IMG]
[/SPOILER]

[SIZE="5"][COLOR="DarkOrchid"]Start[/COLOR][/SIZE]
1. Unpack the zip into any folder.
2. Open a terminal in that folder and run: [COLOR="Plum"]./aph-data-explorer[/COLOR]
3. To add it to your app menu, with its icon: [COLOR="Plum"]./install.sh[/COLOR]

[COLOR="Plum"]install.sh[/COLOR] writes [COLOR="Plum"]~/.local/share/applications/aph-data-explorer.desktop[/COLOR] pointing at wherever this folder is. Run it again if you move the folder; [COLOR="Plum"]./install.sh --uninstall[/COLOR] removes the entry.

[SIZE="4"][COLOR="DarkOrchid"]Rust App[/COLOR][/SIZE]
The [COLOR="Plum"]rust/[/COLOR] folder holds a native build of the same app, written in Rust: one file, no Python or PySide6. It builds as:
[LIST]
[*] [COLOR="Plum"]aph-data-explorer-linux-x64[/COLOR], a plain executable;
[*] [COLOR="Plum"]APH_Data_Explorer-x86_64.AppImage[/COLOR], one file that runs on most distros and the Steam Deck.
[/LIST]
EsoExtractData, Wine and Proton stay outside it. Link the EsoExtractData folder and pick Wine or a Proton build in Menu > Settings > Engine; Menu > About has the credits and every license.

[SIZE="4"][COLOR="Orange"]VirusTotal Scan[/COLOR][/SIZE]
[LIST]
[*][URL="https://www.virustotal.com/gui/file/41fe2d2580ffd551050416115271f6ab4e457aef6a622c25492a9172b06a7907"]APH_Data_Explorer-x86_64.AppImage[/URL]
[/LIST]

[SIZE="4"][COLOR="Yellow"]Using It[/COLOR][/SIZE]
[LIST]
[*] [b][COLOR="Lime"]Archive chips:[/COLOR][/b] the chips across the top switch between eso [COLOR="Gray"][i](the depot)[/i][/COLOR], game [COLOR="Gray"][i](UI and client files)[/i][/COLOR], the voice archives and the sound sets. The box on the left switches between live and PTS.
[*] [b][COLOR="Lime"]Folders:[/COLOR][/b] the tree on the left jumps anywhere; [b]Pinned[/b] keeps the folders you use often [COLOR="Gray"][i](right click a folder in the list, or press Pin folder)[/i][/COLOR].
[*] [b][COLOR="Lime"]The list:[/COLOR][/b] the middle shows the open folder. Double click or Enter to open, Backspace to go up, click the path at the top to jump back. Sort by name, type or size.
[*] [b][COLOR="Lime"]Search:[/COLOR][/b] case-insensitive, either slash direction, #12345 for a file index, Regex for patterns, and either this archive or every archive.
[*] [b][COLOR="Lime"]The inspector:[/COLOR][/b] previews the selected file on the right. DDS, .xv4 [COLOR="Gray"][i](a DDS texture in a small wrapper)[/i][/COLOR] and other images show on a checkerboard; Lua, XML and shaders as text; .lang as a CSV table; sounds in a player with play/pause, a seek bar, a volume slider and an Output box; anything else as hex. For a folder it shows its size and what kinds of files it holds.
[*] [b][COLOR="Lime"]Audio output:[/COLOR][/b] System default follows your desktop's default output when it changes, for example when Bluetooth headphones connect. The depot's numbered sound rows are Ogg or WAV once fetched.
[*] [b][COLOR="Lime"]The queue:[/COLOR][/b] collects folders, files and search results at the bottom [COLOR="Gray"][i](Ctrl+E shows or hides it; drag its top edge to resize)[/i][/COLOR]. Untick kinds you don't want, add a name filter, pick where to write and whether to keep the archive's folder paths, convert DDS to PNG or LANG to CSV, then Extract. The app works out the fastest set of EsoExtractData runs and keeps only what you picked.
[*] [b][COLOR="Lime"]Menu:[/COLOR][/b] queue files by name or extension, map tiles only, everything sorted into kinds [COLOR="Gray"][i](hours, around 500 GB)[/i][/COLOR], LANG tools [COLOR="Gray"][i](to CSV, to text, back to LANG, compare two files)[/i][/COLOR], settings, theme [COLOR="Gray"][i](Dark or Light)[/i][/COLOR] and accent color [COLOR="Gray"][i](green or blue)[/i][/COLOR].
[/LIST]

[SIZE="4"][COLOR="Orange"]Files It Keeps[/COLOR][/SIZE]
[LIST]
[*] [COLOR="Plum"]~/.cache/aph-data-explorer/tables/[/COLOR]: each archive's file table, rebuilt when the .mnf changes after a game patch [COLOR="Gray"][i](Menu > Read the file tables again forces it)[/i][/COLOR].
[*] [COLOR="Plum"]~/.cache/aph-data-explorer/preview/[/COLOR]: fetched files for previews, trimmed to the size set in Settings.
[*] [COLOR="Plum"]~/.config/APH/DataExplorer.conf[/COLOR]: game folders, the EsoExtractData folder, the Wine/Proton choice, extracted folders, pins, theme and the last queue options.
[*] Wine prefixes: [COLOR="Plum"]~/.local/share/wineprefixes/esoextract[/COLOR] [COLOR="Gray"][i](Wine)[/i][/COLOR] and [COLOR="Plum"]esoextract-proton[/COLOR] [COLOR="Gray"][i](Proton)[/i][/COLOR].
[/LIST]

[center]
[SIZE="5"][COLOR="Red"]License[/COLOR][/SIZE]

Copyright © 2026 [COLOR="#FF69B4"]@APHONlC[/COLOR]. All rights reserved. See LICENSE.md

[COLOR="Gray"][i](For permissions or inquiries, contact [COLOR="#FF69B4"]@APHONlC[/COLOR] on ESOUI.)[/i][/COLOR]

[b]Disclaimer:[/b]
[b]Licensing Boundary:[/b] The all-rights-reserved terms above cover only this project's own code and logic. I do not claim ownership of the names, trademarks, brands or code of any third-party tools, libraries, add-ons or services it works with, depends on or is compatible with. This license grants no rights to any of them and does not override their own licenses or Terms of Service.
[b]Not bundled:[/b] EsoExtractData, its DLLs, Wine and Proton are not part of this project and are not distributed with it. You download and install them yourself, under their own terms.
[b]Liability:[/b] Provided "as is."

This application is not created by, affiliated with, or sponsored by ZeniMax Media Inc. or its affiliates. The Elder Scrolls® and related logos are registered trademarks or trademarks of ZeniMax Media Inc. in the United States and/or other countries. All rights reserved.

[SIZE="5"][COLOR="Red"]Credits[/COLOR][/SIZE]
[b][COLOR="Orange"]I would like to thank the following:[/COLOR][/b]
[COLOR="Gray"][i](For providing resources and their awesome projects)[/i][/COLOR]
[url="https://en.uesp.net/wiki/ESOMod:EsoExtractData"][color=#fa9c1b]EsoExtractData[/color][/url][COLOR="Gray"][i](Dave Humphrey, UESP: reads every archive file this app shows)[/i][/COLOR]
[color=#fa9c1b]Oodle[/color][COLOR="Gray"][i](RAD Game Tools, now Epic Games: the decompressor inside EsoExtractData, oo2core_8_win64.dll)[/i][/COLOR]
[url="https://doc.qt.io/qtforpython-6/"][color=#fa9c1b]Qt for Python (PySide6)[/color][/url][COLOR="Gray"][i](the window)[/i][/COLOR]
[url="https://python-pillow.github.io/"][color=#fa9c1b]Pillow[/color][/url][COLOR="Gray"][i](DDS and image previews)[/i][/COLOR]
[url="https://github.com/emilk/egui"][color=#fa9c1b]egui[/color][/url][COLOR="Gray"][i](the Rust app's window; its Menu > About lists every crate it uses)[/i][/COLOR]
[url="https://www.winehq.org/"][color=#fa9c1b]Wine[/color][/url] and Proton[COLOR="Gray"][i](run EsoExtractData on Linux)[/i][/COLOR]

[b][COLOR="Orange"]Testers & Suggestions:[/COLOR][/b]
[color="#FF69B4"]@Drakius192[/color]

[b][color=#9CD04C]Check out my other addons/projects:[/color][/b]

[url="https://www.esoui.com/downloads/fileinfo.php?id=4388#info"][color=#fa9c1b]Auto Lua Memory Cleaner[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4116#info"][color=#fa9c1b]Permanent Memento[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=3249#info"][color=#fa9c1b]Tamriel Trade Center, HarvestMap, ESO-Hub, ESOUI Auto-Updater[/color][/url] [COLOR="Gray"][i](Linux, macOS, SteamDeck, & Windows)[/i][/COLOR]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4965#info"][color=#fa9c1b]APH Search[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4964#info"][color=#fa9c1b]APH-On Manager[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4963#info"][color=#fa9c1b]APH Profiler[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4962#info"][color=#fa9c1b]APH FPS Graph[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4961#info"][color=#fa9c1b]APH CodeRunner[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4922#info"][color=#fa9c1b]Character Bound Item Hider[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4923#info"][color=#fa9c1b]One APH a Time[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4960#info"][color=#fa9c1b]ALC Benchmark[/color][/url]
[url="https://www.esoui.com/downloads/fileinfo.php?id=4917#info"][color=#fa9c1b]LibAPH[/color][/url]

[b][color=#ff3300][SIZE="4"]Bug Reports[/SIZE][/color][/b]
If you encounter any issues, please submit a report [url="https://www.esoui.com/portal.php?id=360&a=listbugs"]here[/url]
For feature requests, please submit them [url="https://www.esoui.com/portal.php?id=360&a=listfeatures"]here[/url]
[/center]
