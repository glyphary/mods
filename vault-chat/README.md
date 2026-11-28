# Vault Chat

A Glyphary plugin. It adds a chat panel to the right drawer where you talk to Claude Code or Codex about your notes. The agent is the one installed on your computer, signed in with your own subscription, and it works in the vault folder, so it can search and read any note.

Install it from Glyphary: open Settings, Plugins, choose Browse plugins, and press Install.

It shows the program features of the host runtime: two declared programs, a chat panel drawn by Glyphary with two modes, the `chat` and `reply` calls, the `retrieve` request, two commands, and two items in the menu of selected text. It also shows a plugin building its own search by meaning from web requests, a secret, and the store.

## Using it

Install Claude Code, Codex, or both, and sign in to each from a terminal once. Enable the plugin under Settings, Plugins. Its card lists each program with the exact command it runs. Turn on the ones you want. Nothing runs before that, and the choice is kept on this device only.

Open the Chat tab in the right drawer and send a message. The plugin tells the agent which note is open and what text is selected, so "summarize this" works. When the agent wants to run a command or change a file, a card asks first. Notes a message changed are listed under the answer, each with its changed lines and a Revert button.

There are two more ways to start a chat. Select text in a note, right-click, and choose Ask About Selection. Or choose Run a Prompt Note, from the same menu or from the command palette.

## Vault QA

The list beside the agent picker switches between Chat and Vault QA. In Vault QA the plugin first asks Glyphary for the passages of the vault that fit your question, then has the agent answer from them and name the notes it used. The notes that were found are listed under the answer as links.

A QA answer cannot change anything. Whatever the agent asks to run or edit during that message is declined. The folders for saved chats and prompt notes are left out of the search, so old answers are not found as if they were notes.

By default the search is by keywords. Glyphary does it on your device and nothing is sent anywhere.

### Searching by meaning

The plugin can also find passages that mean the same as your question without sharing its words. It does this itself, with an embedding service and your own API key:

1. In the plugin's card under Settings, Plugins, save your API key in the Embedding API key field. Without a key Vault QA searches by keywords only. The model is `text-embedding-3-small` unless you change it.
2. Run Index Vault for Vault QA from the command palette. The status bar shows the progress.
3. Ask in Vault QA as before.

Indexing sends the text of your notes to the service, once per passage, and keeps one small vector per passage in the plugin's own data on this device. The key stays in the device credential store and the plugin never sees it. A question sends only the question. Nothing is sent before you run the command.

Run the command again after you have written or changed notes. The index keeps each note's checksum and the time it last changed, so a later run skips every unchanged note without reading it and sends only what is new or changed. Until then an edited note is found by its words alone. To end a run early, open the command palette and choose Stop: Index Vault for Vault QA. The notes indexed so far are kept, and the next run picks up the rest. On a very large vault the command stops after a while and asks you to run it again, which continues where it stopped. Clear data in the plugin's card removes the index.

The plugin may only call `api.openai.com`, the host its manifest declares. For another service that speaks the same protocol, change the Embedding endpoint setting and add `network:<its host>` to the permissions in `plugin.json`. The model must accept a `dimensions` value of 256, as the `text-embedding-3` models do.

## Prompt notes

A prompt note is an ordinary note in the `Prompts` folder. Its name is what the list shows, and its text is the prompt. Frontmatter is left out. Two placeholders are filled in:

| Placeholder | Becomes |
| --- | --- |
| `{selection}` | The selected text. |
| `{note}` | The path of the open note. |

A prompt with neither placeholder gets the same line about the open note and selection that an ordinary message gets.

```markdown
Rewrite the following so it is half as long and keeps every fact.

{selection}
```

## Settings

| Setting | Default | Meaning |
| --- | --- | --- |
| Tell the agent which note is open | On | Adds the open note's path and the selection to each message. |
| Save each chat as a note | On | Writes the conversation to a note after every answer. |
| Folder for saved chats | `Chats` | Where those notes go. The folder is created when it is missing. |
| Folder for prompt notes | `Prompts` | Where prompt notes are read from. |
| Embedding model | `text-embedding-3-small` | The model used to search by meaning. |
| Embedding API key | None | Your key for the embedding service, kept in the device credential store. Without one Vault QA searches by keywords only. |
| Embedding endpoint | OpenAI | The address embeddings are requested from. |

A saved chat is named after its start time and first message, such as `Chats/2026-11-24 0705 Summarize this note.md`.

## Permissions

The plugin asks for `selection:read` to pass the selection along, `vault:read` to search the vault and read prompt notes, and `vault:write` to save chats. `store` and `network:api.openai.com` are for the search by meaning and go unused until you set it up. The agent itself is a separate matter. It runs as you, with its own settings, and is not limited by these permissions.

## Building

Rebuild `plugin.wasm` from this folder:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown --target-dir "${TMPDIR:-/tmp}/glyphary-vault-chat"
cp "${TMPDIR:-/tmp}/glyphary-vault-chat/wasm32-unknown-unknown/release/glyphary_plugin.wasm" plugin.wasm
```

`cargo test` runs the prompt and file name rules on their own. `build.sh` at the root of this repository rebuilds every plugin and the catalog.
