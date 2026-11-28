# Tag Rename

A Glyphary plugin. It renames a tag and its sub-tags in every note of the vault, so renaming `work` to `job` also turns `work/urgent` into `job/urgent`. It rewrites inline `#tags` outside code fences and the entries of the frontmatter `tags:` property.

Install it from Glyphary: open Settings, Plugins, choose Browse plugins, and press Install.

It shows three host features: a prompt and a confirmation drawn by Glyphary, an item in the menu of a tag, and a change that reads and rewrites many notes in one command.

There are two ways to start it. Right-click a tag in the Tags drawer and choose Rename Tag, or run Rename a Tag from the command palette and pick the tag from a list. The plugin asks for the new name. When that name already exists it warns that the two tags will merge, which cannot be undone.

One run rewrites up to 400 notes and reports how many are left. Notes that are locked or have unsaved edits are refused by Glyphary, and the status bar names the first one.

Rebuild `plugin.wasm` from this folder:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown --target-dir "${TMPDIR:-/tmp}/glyphary-tag-rename"
cp "${TMPDIR:-/tmp}/glyphary-tag-rename/wasm32-unknown-unknown/release/glyphary_plugin.wasm" plugin.wasm
```

`cargo test` runs the renaming rules on their own. `build.sh` at the root of this repository rebuilds every plugin and the catalog.

Then enable it under Settings, Plugins. It asks for `vault:read` and `vault:write` to find and rewrite the notes, and for `document:read` and `document:write` to rewrite the note that is open in the editor.
