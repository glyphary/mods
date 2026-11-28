#!/bin/sh
# Builds every plugin's plugin.wasm, then rewrites index.json.
# The path remap keeps the builder's home folder out of the published files.
set -e
cd "$(dirname "$0")"
target="${TMPDIR:-/tmp}/glyphary-mods-target"

for manifest in */Cargo.toml; do
  plugin="$(dirname "$manifest")"
  RUSTFLAGS="--remap-path-prefix=$HOME=~" cargo build --manifest-path "$manifest" --release \
    --target wasm32-unknown-unknown --target-dir "$target/$plugin"
  cp "$target/$plugin/wasm32-unknown-unknown/release/glyphary_plugin.wasm" "$plugin/plugin.wasm"
done

node build-index.mjs
