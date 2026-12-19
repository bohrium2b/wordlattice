{
  description = "Word Lattice — a clue-first Wordle companion and solver";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/c555305170f8bdcc9d420912c04cdf3d6d61d08c";
    nixpkgs-darwin.url = "github:NixOS/nixpkgs/nixpkgs-26.05-darwin";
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
      nixpkgs-darwin,
      crane,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;

      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];

      forAllSystems = f: lib.genAttrs systems (system: f system);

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

      perSystem = forAllSystems (
        system:
        let
          # nixpkgs 26.11 dropped x86_64-darwin. Use the 26.05 Darwin branch for Intel macOS;
          # it has an older wasm-bindgen-cli, so web is built on the other systems.
          isIntelDarwin = system == "x86_64-darwin";
          hasWeb = !isIntelDarwin;
          pkgs = import (if isIntelDarwin then nixpkgs-darwin else nixpkgs) {
            inherit system;
            overlays = [ (import rust-overlay) ];
          };

          # Read the version from Cargo.toml so release-plz only bumps one place.
          appVersion = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

          rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;
          wasmBindgen = pkgs.wasm-bindgen-cli;

          isDarwin = pkgs.stdenv.hostPlatform.isDarwin;
          isLinux = pkgs.stdenv.hostPlatform.isLinux;

          linuxInputs = with pkgs; [
            libGL
            libxkbcommon
            wayland
            libx11
            libxcursor
            libxext
            libxi
            libxrandr
            libxcb
          ];

          commonArgs = {
            inherit src;
            pname = "wordlattice";
            strictDeps = true;
            nativeBuildInputs = lib.optionals isLinux [ pkgs.pkg-config ];
            buildInputs = lib.optionals isLinux linuxInputs;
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
              version = appVersion;
              inherit cargoArtifacts;
              doCheck = false;
              cargoBuildExtraArgs = "-p wordapp --bin wordlattice";
              installPhase =
                if isDarwin then
                  ''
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
                      <key>CFBundleShortVersionString</key><string>${appVersion}</string>
                      <key>CFBundleVersion</key><string>1</string>
                      <key>LSMinimumSystemVersion</key><string>11.0</string>
                      <key>NSHighResolutionCapable</key><true/>
                    </dict>
                    </plist>
                    PLIST

                    ln -s "$app/MacOS/wordlattice" "$out/bin/wordlattice"

                    runHook postInstall
                  ''
                else
                  ''
                    runHook preInstall

                    install -Dm755 target/release/wordlattice "$out/bin/wordlattice"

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
              version = appVersion;
              cargoArtifacts = webDeps;
              doCheck = false;
              doNotPostBuildInstallCargoBinaries = true;
              nativeBuildInputs = commonArgs.nativeBuildInputs ++ [ wasmBindgen ];

              buildPhase = ''
                runHook preBuild

                expected="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/[version = \"]/, ""); print; exit}' Cargo.lock)"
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
            inherit desktop;
            tests = craneLib.cargoTest (
              commonArgs
              // {
                inherit cargoArtifacts;
                cargoTestExtraArgs = "--workspace";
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
          }
          // lib.optionalAttrs hasWeb {
            inherit web;
          };
        in
        {
          packages = {
            default = desktop;
            wordapp = desktop;
          }
          // lib.optionalAttrs hasWeb {
            inherit web;
          };

          checks = checks // {
            default = pkgs.symlinkJoin {
              name = "wordlattice-checks";
              paths = builtins.attrValues checks;
            };
          };

          devShells.default = craneLib.devShell {
            packages = [
              rustToolchain
              pkgs.python3
            ]
            ++ lib.optional hasWeb wasmBindgen;
            nativeBuildInputs = commonArgs.nativeBuildInputs;
            buildInputs = commonArgs.buildInputs;
            shellHook = ''
              echo "Word Lattice development shell"
              echo "  desktop: cargo run --release -p wordapp"
              echo "  tests:   cargo test --workspace"
              echo "  web:     ./scripts/build-web.sh"
              echo "  serve:   python3 -m http.server 8080 --directory dist"
            '';
          };

          apps = {
            default = {
              type = "app";
              program = "${desktop}/bin/wordlattice";
            };
            wordapp = {
              type = "app";
              program = "${desktop}/bin/wordlattice";
            };
          }
          // lib.optionalAttrs hasWeb {
            serve = {
              type = "app";
              program = "${serve}/bin/wordlattice-serve";
            };
          };

          formatter = pkgs.nixfmt;
        }
      );
    in
    {
      packages = builtins.mapAttrs (_: value: value.packages) perSystem;
      checks = builtins.mapAttrs (_: value: value.checks) perSystem;
      devShells = builtins.mapAttrs (_: value: value.devShells) perSystem;
      apps = builtins.mapAttrs (_: value: value.apps) perSystem;
      formatter = builtins.mapAttrs (_: value: value.formatter) perSystem;
    };
}
