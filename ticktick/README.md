# TickTick Tasks

A Glyphary plugin. It fetches your open tasks from [TickTick's Open API](https://developer.ticktick.com/docs/openapi.md) and keeps them as a checklist in one note, `TickTick.md` by default. It syncs when the plugin starts, every 15 minutes, and when you run Sync TickTick Tasks. A panel in the right drawer shows the last list.

Install it from Glyphary: open Settings, Plugins, choose Browse plugins, and press Install.

It shows four host features: an HTTPS request to a declared host, a token kept in the device credential store, the plugin's own key/value store, and background runs.

This is a one-way pull. Ticking a box in the note does not complete the task in TickTick.

## Connect it

Enable the plugin under Settings, Plugins. There are two ways to give it access.

The quick way is a personal API token. In the TickTick web app open Settings, Account, API Token, create a token, paste it into the plugin's API token field, and press Save.

The other way is OAuth. Register an application in the TickTick developer portal with the redirect URL `http://127.0.0.1:8765/callback`. Enter its client id and client secret in the plugin's settings, save the secret, and press Connect. Your browser opens TickTick's consent page, and Glyphary stores the resulting token.

Either way the token stays in the Keychain on macOS or the Credential Manager on Windows. The plugin never receives it. Its request names the token as `{{secret:token}}` and Glyphary fills it in when sending.

## What it may reach

The manifest declares two hosts: `api.ticktick.com` for the tasks and `ticktick.com` for the OAuth token exchange. It has `vault:write` to keep the note up to date and no permission to read your notes.

## Build

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown --target-dir "${TMPDIR:-/tmp}/glyphary-ticktick"
cp "${TMPDIR:-/tmp}/glyphary-ticktick/wasm32-unknown-unknown/release/glyphary_plugin.wasm" plugin.wasm
```

Try it without an account by giving the harness a canned answer. The harness is in the Glyphary repository, so run this from a checkout of it with the path to this folder:

```sh
echo '{"status":200,"body":"[{\"title\":\"Buy milk\"}]"}' > /tmp/tasks.json
node skills/glyphary-plugin/run-plugin.mjs /path/to/mods/ticktick \
  --event command --id sync --http-response /tmp/tasks.json
```
