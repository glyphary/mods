# Backlinks

A Glyphary plugin. It searches the vault for notes that link to the open note, shows them in a panel in the right drawer, and adds an Insert Backlinks List command. A fenced code block with the language `backlinks` shows the same list inside a note, for the note named in the block or for the open note when the block is empty. Its settings show the three control types: a text field for the heading, a dropdown for the order, and a switch for the insert button.

Install it from Glyphary: open Settings, Plugins, choose Browse plugins, and press Install.

Rebuild `plugin.wasm` from this folder:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown --target-dir "${TMPDIR:-/tmp}/glyphary-backlinks"
cp "${TMPDIR:-/tmp}/glyphary-backlinks/wasm32-unknown-unknown/release/glyphary_plugin.wasm" plugin.wasm
```

`build.sh` at the root of this repository rebuilds every plugin and the catalog.
