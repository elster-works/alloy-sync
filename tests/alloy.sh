#!/usr/bin/env bash
# Run from the Sync development shell with a sibling Alloy checkout.
set -euo pipefail
sync=$(cd "$(dirname "$0")/.." && pwd)
alloy=$(cd "${1:-$sync/../alloy}" && pwd)
cd "$sync"
SYNC_TEST_BINARY=$(cargo test --locked -j 1 --no-run --message-format=json | jq -r 'select(.profile.test and .executable != null) | .executable')
export SYNC_TEST_BINARY
overlay=$(mktemp)
trap 'rm -f "$overlay"' EXIT
jq -n --arg src "$sync/tests" --arg dst "$alloy/server/internal/api" '{Replace:{($dst+"/uploadsapi/sync_test.go"):($src+"/sync_test.go"),($dst+"/authapi/sync_test.go"):($src+"/device_test.go")}}' > "$overlay"
cd "$alloy"
nix develop -c go -C server test -p 1 -count=1 -overlay "$overlay" -v \
    ./internal/api/uploadsapi ./internal/api/authapi -run '^TestRuneSync$'
