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

The flake provides desktop packages and checks for `x86_64-linux`, `aarch64-linux`, `x86_64-darwin`, and `aarch64-darwin`. The web bundle and `serve` app are available for all of these except `x86_64-darwin`: nixpkgs 26.11 dropped Intel macOS support, so that system uses the 26.05 Darwin branch, which ships an older `wasm-bindgen-cli` than `Cargo.lock`. GitHub Actions builds the web bundle on Linux.

```bash
# Desktop app for the current system
nix build
./result/bin/wordlattice
# macOS also creates: ./result/Applications/Word Lattice.app

# Desktop app for a specific system
nix build .#packages.x86_64-linux.default
nix build .#packages.aarch64-linux.default
nix build .#packages.x86_64-darwin.default
nix build .#packages.aarch64-darwin.default

# Web bundle (static files in ./result/; not on x86_64-darwin)
nix build .#web

# Serve the built web bundle at http://localhost:8080 (not on x86_64-darwin)
nix run .#serve

# Run tests, clippy, formatting, desktop build, and web build
nix flake check
nix flake check --system x86_64-linux
```

Nix flakes only copy files tracked by Git. If you add a new source file, stage it first with `git add <file>` (a commit is not needed) before running `nix build`.

Windows desktop builds (`x86_64`) use the pinned Rust toolchain directly with Cargo, not Nix. On Intel macOS (`x86_64-darwin`), build the web bundle on Linux, in CI, or with `cargo` and a matching `wasm-bindgen-cli` outside the flake.

## GitHub Actions

- `.github/workflows/ci.yml` runs the flake checks on Linux and macOS (both x86_64 and aarch64) and builds and tests on Windows x86_64.
- `.github/workflows/release-plz.yml` runs release-plz on every push to `main`. It opens a release PR that bumps the version in `Cargo.toml` and `Cargo.lock` and updates the changelog. It reads the bump from conventional commit messages (`fix:`, `feat:`, `feat!:`). Merging the PR creates the tag `vX.Y.Z`. This workflow needs a repository secret named `RELEASE_PLZ_TOKEN` that holds a personal access token with `contents: write` and `pull-requests: write`. GitHub does not start tag-triggered workflows from tags made by the built-in `GITHUB_TOKEN`, so a personal token is required.
- `.github/workflows/release.yml` builds desktop artifacts for Linux and macOS (both arches), a Windows x86_64 zip, and the web bundle (on Linux). Pushing a tag such as `v0.1.0` publishes these files as a GitHub release. You can also run it manually from the Actions tab.
- `.github/workflows/docker.yml` builds the desktop image from `Dockerfile` and pushes it to GitHub Container Registry (`ghcr.io/<owner>/wordlattice`). Tags such as `v0.1.0` push `0.1.0` and `0.1`. Run it manually from the Actions tab to push `latest`.
- `.github/workflows/pages.yml` builds the web bundle on every push to `main` and on tags. It pushes the bundle to the `gh-pages` branch and deploys it with GitHub Pages. Set the repository Pages source to **GitHub Actions** in Settings → Pages.

Nix builds run on the matching GitHub-hosted runner: `ubuntu-24.04`, `ubuntu-24.04-arm`, `macos-15-intel`, and `macos-15`.

## Releasing

1. Merge changes to `main` with conventional commit messages (`fix: ...`, `feat: ...`, `feat!: ...`).
2. Review the release PR that release-plz opens. It bumps `Cargo.toml` and `Cargo.lock` and updates the changelogs.
3. Merge the release PR. Release-plz creates the tag `vX.Y.Z`.
4. The tag starts `release.yml`, `docker.yml`, and `pages.yml`, which publish the release files, the Docker image, and the web page.

`flake.nix` reads the version from `[workspace.package] version` in `Cargo.toml`.

## Docker

The image contains the desktop app. It needs an X11 or Wayland display. On Linux, pass the display socket:

```bash
docker build -t wordlattice .
docker run --rm -e DISPLAY="$DISPLAY" -v /tmp/.X11-unix:/tmp/.X11-unix wordlattice
```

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

The `wasm-bindgen` command-line version must match the version in `Cargo.lock`; the build script checks this and stops if they differ. The `x86_64-darwin` development shell does not include `wasm-bindgen`, because the 26.05 Darwin nixpkgs has an older version.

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
- Fraunces, Inter and JetBrains Mono are bundled with their licence texts in `assets/fonts/`.
- Icon geometry follows the Lucide icon set (ISC licence).
- Word lists come from the official Wordle answer and accepted-guess sets in `assets/words/`.
