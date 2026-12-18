{
  description = "Alloy Sync desktop app";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      libraries = with pkgs; [
        dbus
        fontconfig
        libGL
        libx11
        libxcb
        libxkbcommon
        openssl
        vulkan-loader
        wayland
      ];
      manifest = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package;
      appId = "app.alloy.Sync";
      package = pkgs.rustPlatform.buildRustPackage {
        pname = manifest.name;
        inherit (manifest) version;
        src = pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./LICENSE ./src ./assets ];
        };

        cargoLock = {
          lockFile = ./Cargo.lock;
          # All Rune workspace crates share one checkout.
          outputHashes."rune-0.0.1" = "sha256-as1tp5rP6fF/1/hfURvet5p0DkpsZIzNBiiHv3FmAJ8=";
        };

        nativeBuildInputs = with pkgs; [
          pkg-config
          makeWrapper
          copyDesktopItems
        ];
        buildInputs = libraries;
        nativeCheckInputs = [ pkgs.ffmpeg-headless ];

        desktopItems = [
          (pkgs.makeDesktopItem {
            name = appId;
            desktopName = "Alloy Sync";
            comment = "Sync private drafts and original recordings with Alloy";
            exec = "alloy-sync";
            icon = appId;
            categories = [ "AudioVideo" "Video" ];
            actions.Tray = {
              name = "Start in Tray";
              exec = "alloy-sync --tray";
            };
          })
        ];

        postInstall = ''
          install -Dm644 assets/icon.png "$out/share/icons/hicolor/512x512/apps/${appId}.png"
          install -Dm644 -t "$out/share/licenses/${manifest.name}" \
            LICENSE assets/fonts/MonaSans-LICENSE.txt
          wrapProgram "$out/bin/alloy-sync" \
            --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath libraries}" \
            --prefix PATH : "${pkgs.lib.makeBinPath [ pkgs.ffmpeg-headless pkgs.xdg-utils ]}"
        '';

        meta = {
          homepage = manifest.repository;
          license = pkgs.lib.licenses.mit;
          mainProgram = manifest.name;
          platforms = [ system ];
          description = "Sync private drafts and original recordings with Alloy";
        };
      };
    in
    {
      packages.${system} = {
        default = package;
        alloy-sync = package;
      };

      devShells.${system}.default = pkgs.mkShell {
        packages = with pkgs; [
          cargo
          ffmpeg-headless
          clippy
          pkg-config
          rustc
          rustfmt
        ];

        buildInputs = libraries;
        # Rune loads graphics and windowing libraries dynamically.
        env.LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libraries;
        # Opt into software rendering with VK_DRIVER_FILES=$LAVAPIPE_ICD.
        env.LAVAPIPE_ICD = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.x86_64.json";
      };
    };
}
