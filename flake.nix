{
  description = "Funkbild Sync desktop app";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      inherit (nixpkgs) lib;
      eachSystem =
        f:
        lib.genAttrs [ "x86_64-linux" "aarch64-darwin" ] (system: f nixpkgs.legacyPackages.${system});

      # Rune loads these at runtime on Linux. On macOS it only needs system
      # frameworks, which come with the SDK in stdenv.
      libraries =
        pkgs:
        lib.optionals pkgs.stdenv.hostPlatform.isLinux (
          with pkgs;
          [
            dbus
            fontconfig
            libGL
            libx11
            libxcb
            libxkbcommon
            openssl
            vulkan-loader
            wayland
          ]
        );
    in
    {
      packages = eachSystem (pkgs: rec {
        funkbild-sync = pkgs.callPackage ./packaging/nix/package.nix { libraries = libraries pkgs; };
        default = funkbild-sync;
      });

      devShells = eachSystem (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo
            ffmpeg-headless
            clippy
            pkg-config
            rustc
            rustfmt
          ];

          buildInputs = libraries pkgs;
          env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            LD_LIBRARY_PATH = lib.makeLibraryPath (libraries pkgs);
            # Opt into software rendering with VK_DRIVER_FILES=$LAVAPIPE_ICD.
            LAVAPIPE_ICD = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.x86_64.json";
          };
        };
      });
    };
}
