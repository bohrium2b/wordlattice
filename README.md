# Word Lattice

Word Lattice is a clue-first Wordle workbench. Enter what you know about a word from the game, and it shows every word that still fits, ranked next guesses, and why a guess is informative. It runs as a native desktop app and as a static web page, entirely on your device.

## What it does

- **Letter clues**: add a letter and mark which cells it may occupy, or paste a block of masks such as `_R___` / `O_OOO` / `M__MM` / `V_V_V`. Each letter can be required, allowed exactly once, optional, or absent.
- **Guess feedback**: type a guess and colour its tiles grey, yellow, or green. Click a tile to cycle grey → yellow → green → grey, or right-click a tile to pick a colour from three letter tiles.
- **Automatic fills**: cells already decided by your clues and other guesses are filled in automatically. Clicking a tile overrides its automatic colour.
- **Letter clue sync**: guess feedback also appears in the Letter clues tab under “From guess feedback”, with green cells for known positions.
- **Possibilities**: filter the remaining words, click any word to copy it, or press its down-arrow button to add it to Guess feedback. Counts update as you add information.
- **Ranked guesses**: inspect the best next guesses by information score. Press the info button for bits, worst case, and expected remaining words, or use the down-arrow button to fill that guess into Guess feedback.
- **Dictionaries**: Wordle answers (2,015 words), accepted guesses (14,855 words), or your own plain-text word list. The UI supports 3–10 letter words.
- **Sharing**: copy a share code, or on the web copy a link with a `#p=<code>` fragment. Share codes include word length, clues, feedback, and dictionary choice. Custom word lists and theme stay local.
- **Themes**: light and dark themes, with a sun/moon toggle in the header.

## Project layout

| Path | What it is |
| --- | --- |
| `crates/wordcore/` | Core library: Wordle scoring, letter clues, constraints, candidate filtering, and guess ranking. |
| `crates/wordapp/` | Desktop and web UI built with `eframe` / `egui`. |
| `assets/fonts/` | Inter and JetBrains Mono fonts with their licence files. |
| `assets/words/` | Official Wordle answer and accepted-guess lists. |
| `web/` | HTML shell and loading screen for the web build. |
| `scripts/build-web.sh` | Builds the WebAssembly bundle into `dist/`. |
| `flake.nix`, `flake.lock` | Nix packages, checks, apps, and development shell. |

## Build with Nix

The flake targets `aarch64-darwin`.

```bash
# Desktop app
nix build
./result/bin/wordlattice
# or open: ./result/Applications/Word Lattice.app

# Web bundle (static files in ./result/)
nix build .#web

# Serve the built web bundle at http://localhost:8080
nix run .#serve

# Run tests, clippy, formatting, desktop build, and web build
nix flake check
```

Nix flakes only copy files tracked by Git. If you add a new source file, stage it first with `git add <file>` (a commit is not needed) before running `nix build`.

## Development shell

```bash
nix develop

# In the shell:
cargo run --release -p wordapp     # run the desktop app
cargo test --workspace             # run all tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
./scripts/build-web.sh             # build the web bundle into dist/
python3 -m http.server 8080 --directory dist   # serve the web bundle
```

Open <http://localhost:8080> after serving the web bundle. Browsers do not run WebAssembly modules from `file://` URLs, so use the local server.

The `wasm-bindgen` command-line version must match the version in `Cargo.lock`; the build script checks this and stops if they differ.

## Without Nix

Use the toolchain pinned in `rust-toolchain.toml`, plus `wasm-bindgen-cli` at the version in `Cargo.lock`, and `python3` for serving. Then run the same `cargo` and script commands above.

## Testing a shared puzzle

Load a share code from the Share dialog, or open a link with the code in the fragment:

```text
http://localhost:8080/#p=<share-code>
```

The code is base64url-encoded JSON containing `version`, `len`, `clues`, `guesses`, and `dictionary`.

## Credits and licences

- Workspace source is licensed under MIT (see `Cargo.toml`).
- Inter and JetBrains Mono are bundled with their licence texts in `assets/fonts/`.
- Icon geometry follows the Lucide icon set (ISC licence).
- Word lists come from the official Wordle answer and accepted-guess sets in `assets/words/`.
