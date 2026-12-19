#!/bin/sh
# Package and install the Marbles Soil Spore into the Loam Spore root.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
SPORE="$ROOT/spores/marbles"
LOAM=${LOAM_BIN:-$(command -v loam || true)}
if [ -z "$LOAM" ] && [ -x "$HOME/.local/bin/loam" ]; then LOAM="$HOME/.local/bin/loam"; fi
[ -n "$LOAM" ] || { echo "loam is required" >&2; exit 1; }
DEST=${FUNGOS_SPORE_ROOT:-"$HOME/.local/share/fungos/spores"}
"$LOAM" plugin pack "$SPORE"
"$LOAM" install "$SPORE" --root "$DEST" --allow-unsigned-dev
