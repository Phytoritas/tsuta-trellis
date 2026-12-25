<p align="right"><b>English</b> · <a href="README.ko.md">한국어</a></p>

<p align="center"><img src="site/media/icon-512.png" width="112" height="112" alt=""></p>

<h1 align="center">Tsuta Trellis</h1>

<p align="center">
  A glass file manager for Windows 11.<br>
  Each folder opens in the next column, a green branch marks the way you came,<br>
  and documents unfold right beside the list.
</p>

<p align="center">
  <a href="https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/Tsuta-Trellis-Setup.exe"><img src="assets/download-en.webp" height="52" alt="Download for Windows"></a>
  &nbsp;
  <a href="https://phytoritas.github.io/tsuta-trellis/"><img src="assets/homepage-en.webp" height="52" alt="Visit the homepage"></a>
</p>

<p align="center">
  <a href="https://github.com/Phytoritas/tsuta-trellis/releases/latest"><img src="https://img.shields.io/github/v/release/Phytoritas/tsuta-trellis?label=release&color=106854" alt="Latest release"></a>
  <a href="https://github.com/Phytoritas/tsuta-trellis/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Phytoritas/tsuta-trellis/ci.yml?branch=main&label=tests" alt="State of the tests"></a>
  <img src="https://img.shields.io/badge/Windows%2011-x64-106854" alt="Windows 11, 64-bit">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-106854" alt="MIT License"></a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/hero-dark-en.webp">
  <img src="assets/hero-light-en.webp" alt="The window of Tsuta Trellis in a tomato garden. Four folders stand side by side, a green branch joins them, and the photo of a ripening truss is open on the right.">
</picture>

## See it move

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="assets/columns-dark-en.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/columns-light-en.webp">
  <source media="(prefers-color-scheme: dark)" srcset="assets/tour-dark-en.webp">
  <img src="assets/tour-light-en.webp" alt="A tour of twenty seconds. Folders open to a photo, a PDF is read page by page, the downloads are grouped by type and a map shows what fills the folder.">
</picture>

## What it does

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/read-dark-en.webp">
        <img src="assets/read-light-en.webp" alt="A PDF is selected and its first page stands beside the list.">
      </picture>
      <h3>Read before you open</h3>
      PDF, Word, PowerPoint, Excel, HWP and HWPX files show their pages beside the list. Press <kbd>Space</kbd> to read them large and turn pages with the arrow keys. Office and Hancom Office don't need to be installed.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/room-dark-en.webp">
        <img src="assets/room-light-en.webp" alt="A map of a folder in green areas of different sizes.">
      </picture>
      <h3>See what fills the drive</h3>
      Press <kbd>Space</kbd> on a folder and its contents turn into a map. The larger an area, the more space it takes. Click an area to go inside.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/groups-dark-en.webp">
        <img src="assets/groups-light-en.webp" alt="The downloads in groups of file types, each with its number of files and its size.">
      </picture>
      <h3>Downloads, sorted in one keystroke</h3>
      <kbd>Ctrl</kbd>+<kbd>G</kbd> gathers files by type, with the number and the size of every group. Grouping by date works the same way. The files stay where they are.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/search-dark-en.webp">
        <img src="assets/search-light-en.webp" alt="Documents that contain the word truss, each with the sentence and its page, slide or row.">
      </picture>
      <h3>Find the sentence, then the file</h3>
      <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> looks inside documents, spreadsheets and text, and names the page, slide or row. Choose a result and the preview opens at that place.
    </td>
  </tr>
</table>

- **The way stays in sight.** The folders you chose are joined by a branch, so any step of the way is one click back.
- **Undo.** <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back a copy, a move, a new name or a trip to the Recycle Bin.
- **Favorites in your order.** Drag them up and down. The top one is the folder that opens first.
- **One shortcut away.** A closed window waits in the tray, and <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> brings it back from any program.
- **Tabs and two panes.** Open folders in tabs, or split the window and copy from one half to the other.
- **Tags that come along.** Move or rename a file in Trellis and its tags follow. Nothing is written into the file.
- **As clear as you like.** Slide the glass from clear to opaque, in light and dark.
- **Calm with broken files.** Documents are read in a separate process, so the window keeps running when one of them fails.
- **English and Korean.** The language follows Windows, and the settings can change it.

## Side by side with Windows Explorer

The time from opening a folder until its names are on the screen. Shorter is better.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/speed-dark-en.webp">
  <img src="assets/speed-light-en.webp" alt="Bars for five Windows folders. WinSxS with 25,942 items takes Tsuta Trellis 68 ms and Explorer 162 ms, System32 takes 15 and 135 ms, INF 12 and 25 ms, drivers 16 and 29 ms, Cursors 10 and 33 ms.">
</picture>

The bars are medians of fifteen alternating runs on a PC with an AMD Ryzen 9 7950X3D, 64 GB of memory, an NVMe SSD and Windows 11 26H2. The folders had been read before, and a few other programs ran in the background. For Explorer the time covers its file list only, and for Trellis it runs from the click to the drawn names. Your numbers will differ with the drive and the folder, and the [measuring tools](crates/app/examples) let you try your own.

The window is there 0.1 seconds after the start. In the tray, Trellis takes about 60 MB of memory and no processor time.

## Download

| File | What it is |
| --- | --- |
| [Tsuta-Trellis-Setup.exe](https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/Tsuta-Trellis-Setup.exe) | Installs for your account, with a Start menu entry and an uninstaller. No administrator rights needed. |
| [Tsuta-Trellis-Portable.zip](https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/Tsuta-Trellis-Portable.zip) | Unpack it anywhere and run it. Its settings live in your user folder. |
| [SHA256SUMS.txt](https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/SHA256SUMS.txt) | The checksums of both files. |

Tsuta Trellis runs on Windows 11, 64-bit (x64). Windows 10 and ARM are untested.

> [!NOTE]
> The program isn't code signed yet, so Windows may show a warning at the first start. Choose **More info**, then **Run anyway**.
> Every release is built from this repository by GitHub Actions. With the [GitHub CLI](https://cli.github.com) you can check that your file comes from there.
>
> ```powershell
> gh attestation verify .\Tsuta-Trellis-Setup.exe --repo Phytoritas/tsuta-trellis
> ```

To update, run the installer of a newer version. It ends the running Trellis, replaces it and opens your tabs again, and your settings stay as they are. Trellis never looks for updates by itself, so watch the releases of this repository to hear about them.

## First steps

- Click a folder and it opens in the next column. Click a file and its preview appears on the right.
- Closing the window hides it in the tray. Windows 11 keeps new tray icons behind the ^ arrow until you drag them out. <kbd>Ctrl</kbd>+<kbd>Q</kbd> ends Trellis for good.
- A right click on an empty spot offers grouping, sorting and new folders. <kbd>Shift</kbd>+<kbd>F10</kbd> opens the menu of Windows with the entries of your other programs.
- If OneCommander is installed, its favorites are taken over at the first start. Nothing in OneCommander changes.

## Keyboard

| Key | What it does |
| --- | --- |
| Arrow keys | Move between columns and inside a list |
| Letters | Go to the name that begins with them |
| <kbd>Enter</kbd> | Open |
| <kbd>Space</kbd> | Large preview of a file, map of a folder |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Find names in this folder and below |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | Find text inside files |
| <kbd>Ctrl</kbd>+<kbd>G</kbd> | Group by extension |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> | Enter a path |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Undo the last operation, or stop the current one and undo it |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> | Show or hide the window from any program |

<details>
<summary><b>All shortcuts</b></summary>

| Key | What it does |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>C</kbd>, <kbd>Ctrl</kbd>+<kbd>X</kbd>, <kbd>Ctrl</kbd>+<kbd>V</kbd> | Copy, cut, paste |
| <kbd>F2</kbd> | Rename |
| <kbd>Delete</kbd>, <kbd>Ctrl</kbd>+<kbd>D</kbd> | Move to the Recycle Bin |
| <kbd>Shift</kbd>+<kbd>Delete</kbd> | Delete permanently, after a question |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | Select everything |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | New folder |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | Copy the path |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> | Properties |
| <kbd>Shift</kbd>+<kbd>F10</kbd> | Menu of Windows |
| <kbd>Ctrl</kbd>+<kbd>T</kbd>, <kbd>Ctrl</kbd>+<kbd>W</kbd>, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | New tab, close tab, next tab |
| <kbd>Ctrl</kbd>+<kbd>1</kbd>, <kbd>Ctrl</kbd>+<kbd>2</kbd> | One pane, two panes |
| <kbd>Tab</kbd> | Go to the other pane |
| <kbd>Alt</kbd>+<kbd>←</kbd>, <kbd>Alt</kbd>+<kbd>→</kbd>, <kbd>Alt</kbd>+<kbd>↑</kbd> | Back, forward, parent folder |
| <kbd>Ctrl</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>H</kbd> | Preview pane, hidden items |
| <kbd>F5</kbd>, <kbd>Ctrl</kbd>+<kbd>R</kbd> | Refresh |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings |
| <kbd>Ctrl</kbd>+<kbd>Q</kbd> | Quit, together with the tray icon |

In the large preview, <kbd>Page Up</kbd> and <kbd>Page Down</kbd> scroll, <kbd>←</kbd> and <kbd>→</kbd> turn pages or sheets, and <kbd>↑</kbd> and <kbd>↓</kbd> go to the next file. The mouse wheel goes through pictures one by one and reads a document to its end before the next file. Over the name of the file it goes to the next one at once. <kbd>Ctrl</kbd> with the mouse wheel zooms, and <kbd>Ctrl</kbd>+<kbd>0</kbd> returns to the usual size.

</details>

## Previews

| Files | What you see |
| --- | --- |
| PDF, XPS, HWP, HWPX, DOCX, PPTX, ODT, ODP, RTF | Pages or slides |
| XLSX, XLSB, XLS, ODS, CELL, CSV, TSV | Tables, with a tab for every sheet |
| Markdown, HTML, Jupyter notebooks, EPUB | Text that fits the width of the window |
| Pictures, SVG, videos | The picture, or the first scene |
| ZIP, 7z, RAR, TAR, GZ | The list of contents |
| TTF, OTF | A sample of the font |
| Code and plain text | Text with line numbers |
| DOC, PPT | The words without their layout |

## Use it from other programs

| Command | What it does |
| --- | --- |
| `tsuta-trellis [--line N] path` | Opens a folder in a tab. A file is selected in its folder, and the preview begins at line N. |
| `tsuta-trellis --choose-folder [--owner window] [--start folder] [--recent folder]... [--title text] [--button text]` | Asks for a folder and writes its path to the standard output in UTF-8. The exit code is 0 when a folder was chosen and 1 when the user canceled. The title says what the folder is for, and the button what happens then. |
| `tsuta-trellis --tray` | Starts in the tray without a window. |
| `tsuta-trellis --last-tabs` | Starts with the tabs that were open the last time, whatever the settings say. Together with `--tray` they wait there. |
| `tsuta-trellis --quit` | Ends the running Trellis. The exit code is 0 when none is left and 1 while it still works on files. |

After its first start Windows knows the program by this name, so the Run dialog finds it, and so does `start tsuta-trellis` in a terminal.

## Everything stays on your PC

Tsuta Trellis has no network code, no account and no tracking. The GitHub link in the settings opens in your browser. What Trellis remembers is in the folder `%APPDATA%\Tsuta Trellis`.

| File | What is in it |
| --- | --- |
| `settings.json` | Look, favorites, position of the window, open tabs |
| `tags.json` | Tags and the paths they belong to |
| `unfinished.txt` | Temporary files of an interrupted copy, which the next start tidies up |
| `crash.txt` | Notes about a crash |

## Good to know

- PDF pages are drawn by the renderer that comes with Windows. It leaves out some effects, such as gradients that fade to transparent.
- HWP, HWPX, DOCX and PPTX pages are drawn by Trellis itself. Fonts, line spacing and complicated tables can differ from the original program.
- Scanned documents hold pictures of words, which the search in contents doesn't read.
- Previews cover documents up to 192 MiB, the first 50,000 rows of a sheet and the first 256 KB of a text file.
- Tags stay behind when another program moves a file.
- After a deletion, the process can stay for some seconds once you quit, while Windows tidies its list of recent folders. A new window opens at once in the meantime.
- Screen readers and writing to network or cloud drives haven't been tested yet.

## Build it yourself

You need Windows 11 and [Rust](https://rustup.rs) 1.98 or newer.

```powershell
git clone https://github.com/Phytoritas/tsuta-trellis
cd tsuta-trellis
cargo run --release
```

The script `install.ps1` builds the program, installs it for your account and starts it in the tray.

| Folder | What is in it |
| --- | --- |
| `crates/app` | The window with its drawing, keyboard, mouse, tags and settings |
| `crates/files` | Listing, sorting, grouping, searching, sizes, watching, previews and thumbnails |
| `crates/documents` | Reads documents into pages and tables |
| `crates/actions` | Copying, moving, renaming, the Recycle Bin, undo, clipboard, drag and drop |
| `crates/words` | Every text of the program in English and Korean |
| `installer` | The installer and the portable archive |
| `site` | The homepage |

All work with files happens on the threads of the engine, and the window only draws the results. Everything is drawn with Direct2D, without a browser inside.

Ideas, problems and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) tells how to test a change, and how to add a language.

## License

Tsuta Trellis is free under the [MIT License](LICENSE). The libraries it is built with keep their own licenses, which are listed in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

The photos in the pictures are generated, and the files in them are invented. *Tsuta* (蔦) is the Japanese word for ivy, and the columns are its trellis.
