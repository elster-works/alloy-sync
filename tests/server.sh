#!/usr/bin/env bash
# Run from the Sync development shell with a sibling Funkbild checkout.
set -euo pipefail
sync=$(cd "$(dirname "$0")/.." && pwd)
funkbild=$(cd "${1:-$sync/../funkbild}" && pwd)
cd "$sync"
SYNC_TEST_BINARY=$(cargo test --locked -j 1 --no-run --message-format=json | jq -r 'select(.profile.test and .executable != null) | .executable')
export SYNC_TEST_BINARY
work=$(mktemp -d)
cleanup() {
    [ ! -f "$work/db/postmaster.pid" ] || kill -INT "$(head -1 "$work/db/postmaster.pid")" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT
jq -n --arg src "$sync/tests" --arg dst "$funkbild/server/internal/api" '{Replace:{($dst+"/uploadsapi/sync_test.go"):($src+"/sync_test.go"),($dst+"/authapi/sync_test.go"):($src+"/device_test.go")}}' > "$work/overlay.json"

test=(go -C server test -p 1 -count=1 -overlay "$work/overlay.json" -v
    ./internal/api/uploadsapi ./internal/api/authapi -run '^TestRuneSync$')
cd "$funkbild"
if [ "$(uname)" = Darwin ]; then
    # Funkbild's dev shell is Linux only. Use the same tools and a throwaway
    # Postgres that listens on a socket in the temporary folder.
    export WORK="$work"
    nix shell nixpkgs#go nixpkgs#postgresql_17 nixpkgs#ffmpeg-headless -c bash -euo pipefail -c '
        initdb -D "$WORK/db" -U sync --auth=trust -E UTF8 --locale=C > "$WORK/db.log"
        pg_ctl -D "$WORK/db" -l "$WORK/db.log" -w -o "-c listen_addresses= -c fsync=off -k $WORK" start > /dev/null
        export DATABASE_URL="postgres://sync@/postgres?host=$WORK"
        "$@"
    ' _ "${test[@]}" | tee "$work/log"
else
    nix develop -c "${test[@]}" | tee "$work/log"
fi
# Funkbild skips these tests when it finds no database.
if [ "$(grep -c '^--- PASS: TestRuneSync' "$work/log")" -ne 2 ]; then
    echo "The server tests didn't run" >&2
    exit 1
fi
