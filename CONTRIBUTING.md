# Working on Tsuta Win and Tsuta Trellis

[Issues](https://github.com/Phytoritas/tsuta-win/issues) are welcome in English or Korean. Tell us which program you used and how to see the problem. Please remove personal information from pictures and logs. For larger changes, open an issue first so we can agree on the direction.

## Build and test

Use Windows 11 on x64, [Rust](https://rustup.rs) 1.98 or newer with the MSVC toolchain, the Visual Studio C++ build tools and the Windows SDK. Run these commands in PowerShell from the repository root.

```powershell
cargo build --release --locked -p tsuta-win
cargo build --release --locked -p tsuta-trellis
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- --deny warnings
cargo test --workspace --locked --no-fail-fast
```

Build the programs one after the other. In a single command Cargo gives the document readers of Trellis to Tsuta Win as well, and its executable grows by 30 MB. Keep both executables together in `target\release`. The bar looks beside itself for Trellis. [CI](.github/workflows/ci.yml) runs the same checks on Windows. Its log names any tests that need a Windows service or desktop missing from that session.

## Try a change

Open a separate PowerShell window. Give each program an empty folder for its settings. The trial bar sits over your windows without reserving space. `--no-keys` leaves global shortcuts alone. Use the mouse to open Find in one line from the leaf or Full sheet from the clock.

```powershell
$trial = Join-Path $env:TEMP ("tsuta-" + [guid]::NewGuid())
$env:TSUTA_HOME = Join-Path $trial 'Win'
$env:TRELLIS_HOME = Join-Path $trial 'Trellis'
New-Item -ItemType Directory -Path $env:TSUTA_HOME, $env:TRELLIS_HOME
Start-Process .\target\release\tsuta-win.exe -ArgumentList '--trial', '--no-keys'
Start-Process .\target\release\tsuta-trellis.exe
```

These settings folders are separate from your usual ones. File operations still affect real files. Use a sample folder, and close both programs from this same window when you finish.

```powershell
.\target\release\tsuta-win.exe --quit
.\target\release\tsuta-trellis.exe --quit
```

One longer Trellis test moves, copies, renames, deletes and undoes at random. It checks the files and tags after each step. A few hundred small files pass through the Recycle Bin.

```powershell
cargo test -p tsuta-trellis --test walks files_and_tags -- --ignored --nocapture
```

`TRELLIS_SEED`, `TRELLIS_FIRST` and `TRELLIS_ROUNDS` choose another course. `TRELLIS_OTHER_DRIVE` names an empty folder on another drive for moves between drives.

## Capture and measure

[Capture Win](crates/win/examples/capture_win.rs) draws a screen with sample content. [Capture Trellis](crates/app/examples/capture.rs) draws a folder you supply. Both examples list the available steps at the top of the source file.

```powershell
cargo run --release -p tsuta-win --example capture_win -- screen=sheet theme=dark lang=en wait:500 shot:sheet.png
$sample = Join-Path $trial 'Samples'
New-Item -ItemType Directory -Path (Join-Path $sample 'home'), (Join-Path $sample 'Photos')
cargo run --release -p tsuta-trellis --example capture -- $sample favorites= look=dark wait:500 "open:last,Photos" shot:photos.png
```

The `open` step prints the time to the first names and to the full list. [Bench Win](crates/win/examples/bench_win.rs) measures the bar and screens in offscreen windows. Set `TSUTA_HOME` to an empty folder. Use `demo` for sample content. The `real` option runs the services on your PC and can store a file index there.

```powershell
$env:TSUTA_HOME = Join-Path $trial 'Bench'
New-Item -ItemType Directory -Path $env:TSUTA_HOME
cargo run --release -p tsuta-win --example bench_win -- demo rounds=30
cargo run --release -p trellis-files --example measure_files -- $sample
```

| Trellis example | What it measures |
| --- | --- |
| [explorer.rs](crates/app/examples/explorer.rs) | Time to fill the file list in Windows Explorer |
| [measure_files.rs](crates/files/examples/measure_files.rs) | Listing and sorting |
| [measure_search.rs](crates/files/examples/measure_search.rs) | Searching by name in subfolders |
| [measure_documents.rs](crates/files/examples/measure_documents.rs) | First page of a document |
| [measure_actions.rs](crates/actions/examples/measure_actions.rs) | Copying alongside robocopy, using several GB of temporary files |

## Add a language

Copy [en.rs](crates/words/src/en.rs) to a file named after the language, such as `de.rs`. Translate its entries and add `German => de,` to `languages!` in [lib.rs](crates/words/src/lib.rs). Check the language picker in Trellis.

Tsuta Win shares the language choice type. Its [words.rs](crates/win/src/words.rs) and individual screens use `either` for Korean and English. Extend the text selection there and check screen-specific strings and date formats. Capture both programs at a small window size to check that the new text fits.

## Package and release

From a fresh terminal, `.\installer\pack.ps1` packs the two release builds into `dist`. The script downloads Inno Setup and checks its SHA-256 digest. To install for your own account, `.\install.ps1` builds and opens that installer. Use `.\install.ps1 -Built` to reuse both binaries.

Update `[workspace.package]` in [Cargo.toml](Cargo.toml), rebuild to update `Cargo.lock` and add a heading such as `## 0.2.0` to [CHANGELOG.md](CHANGELOG.md). Refresh the notices with [cargo-about](https://github.com/EmbarkStudios/cargo-about). Check the font credits in [about.hbs](about.hbs) against the notices shipped with the programs and the page.

```powershell
cargo about generate --workspace about.hbs --output-file THIRD-PARTY-LICENSES.md
.\installer\notes.ps1
```

Run [Release](.github/workflows/release.yml) manually to check the packages before publishing. Fresh Windows runners test upgrading from Trellis 0.1.1, updating while both programs run, removing the programs, installing from scratch and opening folders with the portable build. The installer tests change Windows settings and run only on disposable GitHub runners.

To publish, push the matching tag, such as `v0.2.0`. After the checks pass, the workflow attests and publishes the installer, the portable archive and `SHA256SUMS.txt`. It then rebuilds the project page from `main`.
