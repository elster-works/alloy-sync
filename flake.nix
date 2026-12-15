{
  description = "Alloy Sync desktop development environment";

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
    in
    {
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
