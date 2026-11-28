#!/bin/sh
set -eu
repo=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd -P)
resolver="$repo/scripts/resolve-records-book.sh"
tmp=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/desktops" "$tmp/work/fpl/project" "$tmp/work/mycelium/project"

cat > "$tmp/desktops/fpl.toml" <<TOML
id = "fpl"
marbles_book = "fpl/avery/marbles"
[[project]]
path = "$tmp/work/fpl/project"
TOML
cat > "$tmp/desktops/mycelium.toml" <<TOML
id = "mycelium"
marbles_book = "mycelium/avery/marbles"
[[project]]
path = "$tmp/work/mycelium/project"
TOML
[ "$(FUNGOS_DESKTOPS_DIR="$tmp/desktops" "$resolver" "$tmp/work/fpl/project")" = "fpl/avery/marbles" ]
[ "$(FUNGOS_DESKTOPS_DIR="$tmp/desktops" "$resolver" "$tmp/work/mycelium/project")" = "mycelium/avery/marbles" ]
[ "$(FUNGOS_DESKTOPS_DIR="$tmp/desktops" FUNGOS_RECORDS_BOOK=personal/avery/marbles "$resolver" "$tmp/work/fpl/project")" = "personal/avery/marbles" ]

cat > "$tmp/desktops/ambiguous.toml" <<TOML
id = "ambiguous"
marbles_book = "other/avery/marbles"
[[project]]
path = "$tmp/work/fpl/project"
TOML
set +e
FUNGOS_DESKTOPS_DIR="$tmp/desktops" "$resolver" "$tmp/work/fpl/project" >/dev/null 2>&1
status=$?
set -e
[ "$status" -eq 3 ]

rm "$tmp/desktops/fpl.toml" "$tmp/desktops/ambiguous.toml"

mkdir -p "$tmp/unowned"
set +e
FUNGOS_DESKTOPS_DIR="$tmp/desktops" "$resolver" "$tmp/unowned" >/dev/null 2>&1
status=$?
set -e
[ "$status" -eq 4 ]
echo "resolve-records-book: ok"
