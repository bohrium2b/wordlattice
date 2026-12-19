# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Existing codebase, not greenfield: Rust workspace using `eframe` / `egui` 0.31 for one shared interface. `crates/wordapp` builds a native desktop binary (`wordlattice`) and a WebAssembly bundle (`scripts/build-web.sh`, output in `dist/`, served as a static page). `crates/wordcore` is the platform-neutral engine. Nix flake provides packages, checks, and a dev shell; Cargo works without Nix.

## Users

Primary user: Wordle players using the tool during a game. They are mid-puzzle, have some information from letter clues and/or guesses already played, and want to know which words still fit and which guess to play next. They use it on their own device, on a daily basis, for a single puzzle at a time.

## Product Purpose

Word Lattice is a clue-first Wordle workbench. The user enters what they know about a word (letter-clue masks and/or guess feedback), sees every word that still fits, and gets ranked next guesses with the reason a guess is informative. Success means the user quickly reaches a confident next guess without losing track of which constraints are active.

## Positioning

The product's main strength is best-ranked next guesses: the app ranks candidate guesses by information score (bits, worst case, expected remaining words) and explains why a guess is informative, so the user can pick the next play with evidence rather than rules of thumb. It also accepts letter-clue masks directly (which cells a letter may occupy), not only played-guess feedback.

## Operating Context

- Two shipped surfaces share one egui interface: a native desktop app and a static web page. Both are first-class; neither has a separate visual language.
- Web build needs a local static server (Game/WASM cannot load from `file://`); share links use a `#p=<code>` fragment.
- Desktop binary uses `eframe` persistence.
- Everything runs on the user's device. No account, no server, no network dependency at runtime.
- Bundled dictionaries: official Wordle answers (2,015 words), accepted guesses (14,855 words), and user-supplied plain-text word lists. UI supports 3–10 letter words.
- Bundled fonts: Inter and JetBrains Mono in `assets/fonts/` with licences.

## Capabilities and Constraints

Confirmed functionality:
- Letter clues: add a letter and mark which cells it may occupy, or paste a block of masks (e.g. `_R___` / `O_OOO` / `M__MM` / `V_V_V`). Each letter can be required, allowed exactly once, optional, or absent.
- Guess feedback: type a guess and colour tiles grey, yellow, green; click to cycle, right-click to pick; automatic fills from clues and other guesses, with manual override.
- Letter-clue sync: guess feedback appears under "From guess feedback" in the Letter clues tab.
- Possibilities list: filter remaining words, click to copy, add a word to Guess feedback.
- Ranked guesses: information score, bits, worst case, expected remaining words; fill a ranked guess into Guess feedback.
- Sharing: copy a share code, or on the web a link with `#p=<code>`. Share codes carry word length, clues, feedback, and dictionary choice; custom words and theme stay local.
- Themes: light and dark, toggled in the header.
- Errors/edge states already present in code: invalid share codes, zero candidates, single candidate, constraint issues view.

Constraints:
- UI is drawn with egui immediate-mode widgets; fonts are bundled, not system fonts.
- No runtime backend or telemetry.
- Web bundle excludes the custom dictionary from share codes.

Open decisions: none recorded yet on pricing, marketing, or external distribution beyond GitHub releases and CI.

## Brand Commitments

- Name: Word Lattice. Tagline used in web shell: "Clue-first Wordle workbench".
- Voice in existing UI copy: plain, direct, sentence case, no hype.
- Existing web shell colors and mark (3×3 lattice tiles) are the incumbent look; treated as evidence, not a locked system.

## Evidence on Hand

- `README.md`: product summary, features, layout, build and release docs.
- `crates/wordcore/`: scoring, clues, constraints, candidate filtering, ranking, share book (book.rs), with tests in `crates/wordcore/tests/engine.rs`.
- `crates/wordapp/src/`: app UI, theme, state, widgets, icons; tests in `crates/wordapp/tests/state.rs`.
- `assets/words/`, `assets/fonts/`: real bundled word lists and licenced fonts.
- `web/index.html`: loading screen with brand mark and error states.
- No testimonials, customers, benchmarks, or press assets exist; do not fabricate them.

## Product Principles

1. Constraints first: every view must make it clear which facts are active and how they change the remaining words.
2. Evidence over guessing: ranked guesses show score and reasoning (bits, worst case, expected remaining), never a bare verdict.
3. Private by default: all solving stays on the user's device; sharing is explicit and self-contained.
4. One interface, two homes: desktop and web are equal; a change to the shared egui UI must work on both.
5. Fast to answer: the user is mid-game, so the path from clue to confident next guess stays short.

## Accessibility & Inclusion

No product-specific standard was confirmed beyond the repository's existing signals: canvas has an `aria-label` in the web shell, the loading screen has `role="status"` / `role="alert"`, and `prefers-reduced-motion` disables the spinner and fade. The egui canvas itself does not expose individual controls to assistive technology; treat keyboard reachability and contrast as ongoing concerns.
