#!/usr/bin/env bash
# The Runtime unit tests exercise input and layout. Render intermediate frames
# too, since focus changes can hit effects absent from the initial frame.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -j 1
# macOS renders with Metal. Elsewhere default to software Vulkan.
if [ "$(uname)" != Darwin ]; then
    export VK_DRIVER_FILES="${VK_DRIVER_FILES:-$LAVAPIPE_ICD}"
fi
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# Each line is one render. Name the picture first.
renders() {
    cat <<'LIST'
welcome --script tests/welcome.json --frames 60 --every 5 --strip
navigation --scene folders --script tests/navigation.json --frames 70 --every 5 --strip
controls --scene folders --script tests/folder-controls.json --frames 60 --every 5 --strip
manage --scene folders --size 760x500 --script tests/manage.json --frames 60 --every 5 --strip
appearance --scene light-account --size 760x500 --script tests/appearance.json --frames 30 --every 5 --strip
activity-tabs --scene activity --size 760x500 --script tests/activity.json --frames 60 --every 5 --strip
browse --scene files --size 760x500 --script tests/browse.json --frames 60 --every 5 --strip
LIST
    for scene in connect light-connect sign-in-error waiting no-folders sync-off single paused removing error \
        recent light-recent game-search reconnect reconnect-two-way quota unlimited two-way two-way-error \
        activity light-activity activity-failed failed activity-search no-activity upload-all \
        manage-two-way downloads light-downloads restore server-only upload downloading; do
        echo "$scene --scene $scene --size 760x500 --snap"
    done
    for scene in connect sign-in-error folders files server-only two-way upload activity failed; do
        echo "${scene}-narrow --scene $scene --size 360x360 --snap"
    done
    for scene in tray light-tray recent-tray upload-tray finished-tray reconnect-tray waiting-tray error-tray failed-tray \
        downloading-tray; do
        echo "$scene --scene $scene --size 374x370 --snap"
    done
}

render() {
    name=$1
    shift
    if ! target/debug/funkbild-sync "$@" "$out/$name.png" > "$out/$name.log" 2>&1 || [ ! -s "$out/$name.png" ]; then
        echo "Could not render $name" >&2
        cat "$out/$name.log" >&2
        return 1
    fi
}
export -f render
export out
renders | xargs -P 4 -L 1 bash -c 'render "$@"' _
echo "Rendered $(find "$out" -name '*.png' | wc -l | tr -d ' ') pictures"
