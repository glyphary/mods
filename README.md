# Glyphary plugins

This repository is the plugin catalog of [Glyphary](https://github.com/glyphary/glyphary). Each folder holds one plugin, and `index.json` lists them all.

| Plugin | What it does |
| --- | --- |
| [Vault Chat](vault-chat) | Chat with Claude Code or Codex about your notes, and ask questions the vault answers. |
| [TickTick Tasks](ticktick) | Keeps your open TickTick tasks as a checklist in one note. |
| [Tag Rename](tag-rename) | Renames a tag and its sub-tags in every note. |
| [Backlinks](backlinks) | Lists the notes that link to the open note. |

## Installing a plugin

In Glyphary, open Settings, go to Plugins, and choose Browse plugins. Glyphary reads `index.json` from this repository and shows each plugin with its description and the permissions it asks for. Install downloads the plugin into the open vault, under `.glyphary/plugins`.

A newly installed plugin is switched off. Switch it on in the same tab once you have read what it may do. When the catalog holds a newer version, the list offers an update. An update that asks for more permissions than the installed version switches the plugin off again.

## How Glyphary checks a download

`index.json` records a SHA-256 checksum for every file of every plugin. Glyphary installs a file only when it matches. A plugin is also validated the same way as one you copy into the vault by hand, so a manifest that asks for something Glyphary does not know is refused.

## Plugins from other repositories

Developer mode, in the same tab, installs a plugin from any public GitHub repository. Enter `owner/repo` when `plugin.json` is at the root, or `owner/repo/folder` when it is in a folder. Glyphary reads the manifest and downloads the files it names.

Such a plugin is not in the catalog, so there is no checksum to compare it with. Install only plugins whose author you trust.

To have your plugin listed here, open a pull request that adds an entry to `index.json` with `repo` set to your repository and `path` set to the plugin's folder:

```json
{
  "id": "clock",
  "name": "Clock",
  "description": "Inserts the time.",
  "author": "Your name",
  "version": "1.0.0",
  "permissions": ["selection:write"],
  "repo": "you/glyphary-clock",
  "path": "",
  "files": [
    { "path": "plugin.json", "sha256": "..." },
    { "path": "plugin.wasm", "sha256": "..." }
  ]
}
```

The checksums pin the listing to the files you published. A new release of your plugin needs a new pull request with the new version and checksums.

## Building

`build.sh` rebuilds `plugin.wasm` for every plugin and rewrites `index.json`. It needs Rust with the `wasm32-unknown-unknown` target, and Node.js.

```sh
rustup target add wasm32-unknown-unknown
./build.sh
```

Run it after changing a plugin, and commit the plugin and `index.json` together. A stale `index.json` makes Glyphary refuse the install, because the checksums no longer match.

The plugin format is described in the [plugin documentation](https://github.com/glyphary/glyphary/blob/main/docs/plugins.md).
