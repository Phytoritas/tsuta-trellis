# Working on Tsuta Trellis

Thank you for looking inside. Problems and ideas are welcome as [issues](https://github.com/Phytoritas/tsuta-trellis/issues), in English or Korean. For a larger change, please open an issue first so that we can agree on the direction.

## Build and test

You need Windows 11 and [Rust](https://rustup.rs) 1.98 or newer.

```powershell
cargo run --release
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```

The same checks run for every pull request. To try a build without touching your own settings, set the environment variable `TRELLIS_HOME` to an empty folder with an absolute path. Trellis then keeps everything there and may run beside your usual window.

```powershell
$env:TRELLIS_HOME = "$env:TEMP\trellis-home"
cargo run --release
```

One longer test moves, copies, renames, deletes and undoes at random, and compares the files and tags with a model after every step. A few hundred small files pass through the Recycle Bin.

```powershell
cargo test -p tsuta-trellis --test walks files_and_tags -- --ignored --nocapture
```

`TRELLIS_SEED`, `TRELLIS_FIRST` and `TRELLIS_ROUNDS` choose another course, and `TRELLIS_OTHER_DRIVE` names an empty folder on another drive for moves between drives.

## Look at a change

The example `capture` draws the window into a picture without opening it. It follows a list of steps, which are described at the top of [capture.rs](crates/app/examples/capture.rs).

```powershell
cargo run --release --example capture -- C:\work look=dark "row:0,Photos" wait:500 shot:picture.png
```

## Add a language

Copy [en.rs](crates/words/src/en.rs) in `crates/words/src` to a file named after the language, for example `de.rs`, and translate the texts in it. Then add the line `German => de,` to the list in [lib.rs](crates/words/src/lib.rs). The new language appears in the settings by itself.

## Measure

| Example | What it measures |
| --- | --- |
| [explorer.rs](crates/app/examples/explorer.rs) | How long the file list of Windows Explorer takes to fill |
| [capture.rs](crates/app/examples/capture.rs) with `open:` | How long the same folder takes in Trellis, from the click to the drawn names |
| [measure_files.rs](crates/files/examples/measure_files.rs) | Listing and sorting |
| [measure_search.rs](crates/files/examples/measure_search.rs) | Searching for a name in all folders below |
| [measure_documents.rs](crates/files/examples/measure_documents.rs) | The first page of a document |
| [measure_actions.rs](crates/actions/examples/measure_actions.rs) | Copying next to robocopy, with several GB of temporary files |

## Release

Raise the version in [Cargo.toml](Cargo.toml), describe the changes in [CHANGELOG.md](CHANGELOG.md) and push a tag such as `v0.2.0`. GitHub Actions builds the program, tries the installer on a fresh Windows, publishes the files and updates the homepage. Started by hand, the workflow Release does the same without publishing. The list of licenses is written by [cargo-about](https://github.com/EmbarkStudios/cargo-about).

```powershell
cargo about generate about.hbs --output-file THIRD-PARTY-LICENSES.md
```
