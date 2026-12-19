# Marbles Spore

`dev.fungos.marbles` is the Soil implementation of the records-backed Marbles
issue tracker. The canonical source lives in this repository under
`spores/marbles`.

- `source/mb.soil` — CLI implementation over `soil:records`
- `source/ui.soil` — read-only Marbles work-graph renderer
- `wit/marbles.wit` — WIT world and imported capability interfaces
- `module.wasm` — compiled component artifact
- `spore.soil` — installable Loam Spore manifest
- `spore.lock` — current package lock generated with current Loam

## Package and install

```sh
loam plugin pack spores/marbles
loam install spores/marbles \
  --root "${FUNGOS_SPORE_ROOT:-$HOME/.local/share/fungos/spores}" \
  --allow-unsigned-dev
```

Or run the helper:

```sh
scripts/install-marbles-spore.sh
```

The package installs into the Spore root with a command surface `mb` and
declares the `soil:records`, `soil:unibus`, and CLI/clock/random grants needed
by the component.
