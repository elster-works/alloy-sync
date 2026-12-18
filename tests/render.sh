#!/usr/bin/env bash
# The Runtime unit tests exercise input and layout. Render intermediate frames
# too, since focus changes can hit effects absent from the initial frame.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -j 1
export VK_DRIVER_FILES="${VK_DRIVER_FILES:-$LAVAPIPE_ICD}"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
target/debug/alloy-sync --script tests/navigation.json --frames 70 --every 5 --strip "$out/navigation.png"
target/debug/alloy-sync --scene folders --script tests/folder-controls.json --frames 60 --every 5 --strip "$out/controls.png"
target/debug/alloy-sync --scene folders --size 760x500 --script tests/manage.json --frames 60 --every 5 --strip "$out/manage.png"
target/debug/alloy-sync --scene light-account --size 760x500 --script tests/appearance.json --frames 30 --every 5 --strip "$out/appearance.png"
for scene in error sign-in-error paused game-search waiting reconnect reconnect-two-way quota unlimited two-way two-way-error manage-two-way downloads light-downloads restore on-alloy downloading; do
    target/debug/alloy-sync --scene "$scene" --size 760x500 --snap "$out/$scene.png"
done
for scene in reconnect-tray waiting-tray error-tray recent-tray downloading-tray; do
    target/debug/alloy-sync --scene "$scene" --size 374x392 --snap "$out/$scene.png"
done
target/debug/alloy-sync --scene files --size 760x500 --script tests/browse.json --frames 60 --every 5 --strip "$out/files.png"
