# Funkbild Sync for Linux and macOS. `libraries` are the ones Rune loads at runtime.
{
  lib,
  stdenv,
  rustPlatform,
  copyDesktopItems,
  ffmpeg-headless,
  libicns,
  makeBinaryWrapper,
  makeDesktopItem,
  pkg-config,
  xdg-utils,
  libraries,
}:

let
  inherit (stdenv.hostPlatform) isDarwin isLinux;
  manifest = (lib.importTOML ../../Cargo.toml).package;
  appId = "app.funkbild.Sync";
  description = "Sync private drafts and original recordings with Funkbild";
  infoPlist = lib.generators.toPlist { escape = true; } {
    CFBundleDevelopmentRegion = "en";
    CFBundleDisplayName = "Funkbild Sync";
    CFBundleExecutable = manifest.name;
    CFBundleIconFile = "icon";
    CFBundleIdentifier = appId;
    CFBundleInfoDictionaryVersion = "6.0";
    CFBundleName = "Funkbild Sync";
    CFBundlePackageType = "APPL";
    CFBundleShortVersionString = manifest.version;
    CFBundleVersion = manifest.version;
    LSApplicationCategoryType = "public.app-category.video";
    LSMinimumSystemVersion = stdenv.hostPlatform.darwinMinVersion or "14.0";
    NSHighResolutionCapable = true;
  };
in
rustPlatform.buildRustPackage {
  pname = manifest.name;
  inherit (manifest) version;
  src = lib.fileset.toSource {
    root = ../..;
    fileset = lib.fileset.unions [
      ../../Cargo.toml
      ../../Cargo.lock
      ../../LICENSE
      ../../src
      ../../assets
    ];
  };

  cargoLock = {
    lockFile = ../../Cargo.lock;
    # All Rune workspace crates share one checkout.
    outputHashes."rune-0.0.1" = "sha256-as1tp5rP6fF/1/hfURvet5p0DkpsZIzNBiiHv3FmAJ8=";
  };

  nativeBuildInputs = [
    pkg-config
    makeBinaryWrapper
  ]
  ++ lib.optional isLinux copyDesktopItems
  ++ lib.optional isDarwin libicns;
  buildInputs = libraries;
  nativeCheckInputs = [ ffmpeg-headless ];

  desktopItems = lib.optional isLinux (makeDesktopItem {
    name = appId;
    desktopName = "Funkbild Sync";
    comment = description;
    exec = manifest.name;
    icon = appId;
    categories = [
      "AudioVideo"
      "Video"
    ];
    actions.Tray = {
      name = "Start in tray";
      exec = "${manifest.name} --tray";
    };
  });

  postInstall = ''
    install -Dm644 -t "$out/share/licenses/${manifest.name}" \
      LICENSE assets/fonts/MonaSans-LICENSE.txt
  ''
  + lib.optionalString isLinux ''
    install -Dm644 assets/icon.png "$out/share/icons/hicolor/512x512/apps/${appId}.png"
    wrapProgram "$out/bin/${manifest.name}" \
      --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath libraries}" \
      --prefix PATH : "${
        lib.makeBinPath [
          ffmpeg-headless
          xdg-utils
        ]
      }"
  ''
  + lib.optionalString isDarwin ''
    app="$out/Applications/Funkbild Sync.app/Contents"
    mkdir -p "$app/MacOS" "$app/Resources"
    printf '%s' ${lib.escapeShellArg infoPlist} > "$app/Info.plist"
    png2icns "$app/Resources/icon.icns" assets/icon.png
    # Apps opened from Finder don't inherit the shell's PATH. The wrapped binary
    # stays in the bundle, because macOS finds Info.plist from its location.
    mv "$out/bin/${manifest.name}" "$app/MacOS/${manifest.name}"
    wrapProgram "$app/MacOS/${manifest.name}" \
      --prefix PATH : "${lib.makeBinPath [ ffmpeg-headless ]}"
    makeWrapper "$app/MacOS/${manifest.name}" "$out/bin/${manifest.name}"
  '';

  meta = {
    inherit description;
    homepage = manifest.repository;
    license = lib.licenses.mit;
    mainProgram = manifest.name;
    platforms = [
      "x86_64-linux"
      "aarch64-darwin"
    ];
  };
}
