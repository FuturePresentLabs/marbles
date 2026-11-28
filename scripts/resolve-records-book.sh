#!/bin/sh
# Resolve the authorized Marbles records book from the existing Desktop
# registry. This is host policy, not a new registry: a Desktop is the durable
# scope, its `marbles_book` is the binding, and its project rows are how the
# caller's checkout is attributed to that Desktop.
#
# The caller may override with FUNGOS_RECORDS_BOOK/RECORDS_BOOK. Otherwise:
#   - exactly one attached Desktop project owns the working directory: use it;
#   - no attached project owns it: ask `mush origin` for a mount/root match;
#   - more than one Desktop book matches: fail closed.
#
# A blank or failed result is intentional. Callers must not fall back to a
# global Personal book.
set -eu

explicit=${FUNGOS_RECORDS_BOOK:-${RECORDS_BOOK:-}}
if [ -n "$explicit" ]; then
    printf '%s\n' "$explicit"
    exit 0
fi

start=${1:-$PWD}
if [ ! -d "$start" ]; then
    echo "marbles book: working directory does not exist: $start" >&2
    exit 2
fi
start=$(cd "$start" && pwd -P)
desktops=${FUNGOS_DESKTOPS_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/fungos/desktops}

if [ ! -d "$desktops" ]; then
    echo "marbles book: Desktop registry not found at $desktops" >&2
    exit 2
fi

# Print `id<TAB>book` for each Desktop project that owns the working directory.
# This is the same small TOML subset the Desktop UI and MCP already read; no
# second format and no guessed path mapping.
matches=$(awk -v start="$start" '
function value(line) {
    sub(/^[^=]*=[[:space:]]*/, "", line)
    sub(/[[:space:]]*#.*$/, "", line)
    gsub(/^"|"$/, "", line)
    return line
}
function emit(path) {
    if (id == "" || book == "" || path == "") return
    if (start == path || index(start, path "/") == 1) print id "\t" book
}
FNR == 1 { emit(path); id = ""; book = ""; in_project = 0; path = "" }
/^[[:space:]]*id[[:space:]]*=/ { id = value($0); next }
/^[[:space:]]*marbles_book[[:space:]]*=/ { book = value($0); next }
/^\[\[project\]\]/ { emit(path); in_project = 1; path = ""; next }
/^\[/ { in_project = 0; next }
in_project && /^[[:space:]]*path[[:space:]]*=/ { path = value($0); next }
END { emit(path) }
' "$desktops"/*.toml 2>/dev/null | sort -u)

count=$(printf '%s\n' "$matches" | sed '/^$/d' | wc -l | tr -d ' ')
if [ "$count" -gt 1 ]; then
    echo "marbles book: working directory is claimed by multiple Desktop books:" >&2
    printf '%s\n' "$matches" | sed 's/^/  /' >&2
    echo "set FUNGOS_RECORDS_BOOK explicitly after choosing one." >&2
    exit 3
fi
if [ "$count" -eq 1 ]; then
    printf '%s\n' "$matches" | cut -f2
    exit 0
fi

# No attached project row: a checkout may live under a Desktop mount/root.
# `mush origin` is the existing resolver for that case; read the same Desktop
# config for the book instead of inventing a fallback.
if command -v mush >/dev/null 2>&1; then
    origin=$(mush origin --json 2>/dev/null || true)
    id=$(printf '%s' "$origin" | sed -n 's/.*"desktop"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
    if [ -n "$id" ]; then
        case "$id" in
            *[!A-Za-z0-9_-]*) id= ;;
        esac
    fi
    if [ -n "$id" ] && [ -r "$desktops/$id.toml" ]; then
        book=$(sed -n 's/^[[:space:]]*marbles_book[[:space:]]*=[[:space:]]*"\(.*\)".*/\1/p' "$desktops/$id.toml" | head -n 1)
        if [ -n "$book" ]; then
            printf '%s\n' "$book"
            exit 0
        fi
    fi
fi

echo "marbles book: no authorized Desktop book owns $start" >&2
echo "set FUNGOS_RECORDS_BOOK explicitly for intentional Personal or unmapped work." >&2
exit 4
