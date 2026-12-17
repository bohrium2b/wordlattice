{
  description = "Word Lattice — a clue-first Wordle companion and solver";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/c555305170f8bdcc9d420912c04cdf3d6d61d08c";
    crane.url = "github:ipetkov/crane";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
      rust-overlay,
    }:
    let
      system = "aarch64-darwin";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ (import rust-overlay) ];
      };
      inherit (pkgs) lib;

      rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
      craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;
      wasmBindgen = pkgs.wasm-bindgen-cli;

      src = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./Cargo.toml
          ./Cargo.lock
          ./rust-toolchain.toml
          ./crates
          ./assets
          ./web
        ];
      };

      commonArgs = {
        inherit src;
        strictDeps = true;
        nativeBuildInputs = [ ];
        buildInputs = [ ];
      };

      cargoArtifacts = craneLib.buildDepsOnly (
        commonArgs
        // {
          pname = "wordlattice-deps";
        }
      );

      desktop = craneLib.buildPackage (
        commonArgs
        // {
          pname = "wordlattice";
          version = "0.1.0";
          inherit cargoArtifacts;
          doCheck = false;
          cargoBuildExtraArgs = "-p wordapp --bin wordlattice";
          installPhase = ''
            runHook preInstall

            mkdir -p "$out/bin" "$out/Applications/Word Lattice.app/Contents/MacOS"
            app="$out/Applications/Word Lattice.app/Contents"
            cp target/release/wordlattice "$app/MacOS/wordlattice"
            chmod +x "$app/MacOS/wordlattice"

            cat > "$app/Info.plist" <<'PLIST'
            <?xml version="1.0" encoding="UTF-8"?>
            <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
            <plist version="1.0">
            <dict>
              <key>CFBundleDevelopmentRegion</key><string>en</string>
              <key>CFBundleDisplayName</key><string>Word Lattice</string>
              <key>CFBundleExecutable</key><string>wordlattice</string>
              <key>CFBundleIdentifier</key><string>dev.wordlattice.app</string>
              <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
              <key>CFBundleName</key><string>Word Lattice</string>
              <key>CFBundlePackageType</key><string>APPL</string>
              <key>CFBundleShortVersionString</key><string>0.1.0</string>
              <key>CFBundleVersion</key><string>1</string>
              <key>LSMinimumSystemVersion</key><string>11.0</string>
              <key>NSHighResolutionCapable</key><true/>
            </dict>
            </plist>
            PLIST

            ln -s "$app/MacOS/wordlattice" "$out/bin/wordlattice"

            runHook postInstall
          '';
        }
      );

      webDeps = craneLib.buildDepsOnly (
        commonArgs
        // {
          pname = "wordlattice-web-deps";
          cargoBuildCommand = "cargoWithProfile build --target wasm32-unknown-unknown";
          cargoBuildExtraArgs = "-p wordapp --lib";
        }
      );

      web = craneLib.buildPackage (
        commonArgs
        // {
          pname = "wordlattice-web";
          version = "0.1.0";
          cargoArtifacts = webDeps;
          doCheck = false;
          doNotPostBuildInstallCargoBinaries = true;
          nativeBuildInputs = [ wasmBindgen ];

          buildPhase = ''
            runHook preBuild

            expected="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/[version = "]/, ""); print; exit}' Cargo.lock)"
            actual="$(wasm-bindgen --version | awk '{print $2}')"
            if [ "$expected" != "$actual" ]; then
              echo "wasm-bindgen CLI $actual does not match Cargo.lock version $expected" >&2
              exit 1
            fi

            cargo build --release --locked --offline --target wasm32-unknown-unknown -p wordapp --lib
            mkdir -p dist
            wasm-bindgen --target web --no-typescript \
              --out-dir dist --out-name wordlattice \
              target/wasm32-unknown-unknown/release/wordapp.wasm
            cp -R web/. dist/

            runHook postBuild
          '';

          installPhase = ''
            runHook preInstall
            mkdir -p "$out"
            cp -R dist/. "$out/"
            runHook postInstall
          '';
        }
      );

      serve = pkgs.writeShellScriptBin "wordlattice-serve" ''
        exec ${pkgs.python3}/bin/python3 -m http.server 8080 --directory "${web}"
      '';

      checks = {
        inherit desktop web;
        tests = craneLib.cargoTest (
          commonArgs
          // {
            inherit cargoArtifacts;
            cargoTestExtraArgs = "--release --workspace";
          }
        );
        clippy = craneLib.cargoClippy (
          commonArgs
          // {
            inherit cargoArtifacts;
            cargoClippyExtraArgs = "--workspace --all-targets -- -D warnings";
          }
        );
        fmt = craneLib.cargoFmt { inherit src; };
      };
    in
    {
      packages.${system} = {
        default = desktop;
        wordapp = desktop;
        inherit web;
      };

      checks.${system} = checks // {
        default = pkgs.symlinkJoin {
          name = "wordlattice-checks";
          paths = builtins.attrValues checks;
        };
      };

      devShells.${system}.default = craneLib.devShell {
        packages = [
          rustToolchain
          wasmBindgen
          pkgs.python3
        ];
        shellHook = ''
          echo "Word Lattice development shell"
          echo "  desktop: cargo run --release -p wordapp"
          echo "  tests:   cargo test --workspace"
          echo "  web:     ./scripts/build-web.sh"
          echo "  serve:   python3 -m http.server 8080 --directory dist"
        '';
      };

      apps.${system} = {
        default = {
          type = "app";
          program = "${desktop}/bin/wordlattice";
        };
        wordapp = {
          type = "app";
          program = "${desktop}/bin/wordlattice";
        };
        serve = {
          type = "app";
          program = "${serve}/bin/wordlattice-serve";
        };
      };

      formatter.${system} = pkgs.nixfmt-rfc-style;
    };
}
