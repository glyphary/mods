//! Vault Chat, a Glyphary plugin for runtime `glyphary-wasm-host@1`.
//!
//! Glyphary draws the chat panel and runs the agent. This module only decides
//! what the agent is told (`chat`) and what happens with its answer (`reply`).
//! Its command and menu items start a chat from a prompt note or a question.
//! In the `qa` mode it first finds the passages that fit the question and has
//! the agent answer from them without changing anything. Glyphary finds
//! passages by their words. With an embedding model set, the plugin also finds
//! them by meaning, from an index it builds and keeps itself (`index.rs`).

mod index;

use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Deserialize)]
struct Call {
    event: String,
    #[serde(default)]
    id: String,
    note: Option<Note>,
    #[serde(default)]
    round: u64,
    #[serde(default)]
    state: Value,
    #[serde(default)]
    responses: Vec<Response>,
    #[serde(default)]
    message: String,
    #[serde(default)]
    mode: String,
    chat: Option<Chat>,
    #[serde(default)]
    settings: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Response {
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: String,
}

#[derive(Deserialize)]
struct Note {
    path: String,
    selection: Option<String>,
}

#[derive(Deserialize)]
struct Chat {
    started: String,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    role: String,
    text: String,
}

/// The message, followed by where the user is. The agent works in the vault
/// folder, so the path is enough for it to read the note itself.
fn prompt(message: &str, note: Option<&Note>) -> String {
    let Some(note) = note else {
        return message.to_string();
    };
    let selection = note.selection.as_deref().unwrap_or("").trim();
    let selected = if selection.is_empty() {
        String::new()
    } else {
        format!(" The selected text is:\n\n{selection}")
    };

    format!("{message}\n\n[Glyphary: the open note is `{}`.{selected}]", note.path)
}

fn status(message: &str) -> Value {
    json!({ "actions": [{ "type": "status", "message": message }] })
}

/// The note without its frontmatter, with `{selection}` and `{note}` filled in.
/// A prompt that names neither gets the usual context line instead.
fn fill(markdown: &str, note: Option<&Note>) -> String {
    let body = markdown
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(markdown, |(_, body)| body)
        .trim();

    if !body.contains("{selection}") && !body.contains("{note}") {
        return prompt(body, note);
    }

    let selection = note.and_then(|note| note.selection.as_deref()).unwrap_or("").trim();

    body.replace("{selection}", selection).replace("{note}", note.map_or("", |note| note.path.as_str()))
}

/// Lists the prompt notes, lets the user pick one, reads it, and sends it.
fn run_prompt(call: &Call) -> Value {
    let folder = folder(call, "prompts", "Prompts");
    let answer = call.responses.first().filter(|response| response.ok).map(|response| &response.value);

    match (call.state["step"].as_str(), answer) {
        (None, _) => json!({ "requests": [{ "type": "listNotes" }], "state": { "step": "list" } }),
        (Some("list"), Some(notes)) => {
            let options: Vec<&str> = notes
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|note| note["path"].as_str())
                .filter_map(|path| path.strip_prefix(&format!("{folder}/")))
                .filter_map(|name| name.strip_suffix(".md"))
                .collect();

            if options.is_empty() {
                return status(&format!("No prompt notes in {folder}"));
            }

            json!({
                "requests": [{ "type": "pick", "title": "Run which prompt?", "options": options }],
                "state": { "step": "pick" }
            })
        }
        (Some("pick"), Some(name)) => {
            let name = name.as_str().unwrap_or_default();

            json!({
                "requests": [{ "type": "readNote", "path": format!("{folder}/{name}.md") }],
                "state": { "step": "read", "name": name }
            })
        }
        (Some("read"), Some(prompt_note)) => json!({ "actions": [{
            "type": "chat",
            "panel": "chat",
            "prompt": fill(prompt_note["markdown"].as_str().unwrap_or_default(), call.note.as_ref()),
            "label": call.state["name"]
        }] }),
        // A dismissed dialog or an unreadable note ends the command quietly.
        _ => json!({ "actions": [] }),
    }
}

fn folder(call: &Call, setting: &str, default: &str) -> String {
    let folder = call.settings.get(setting).map_or("", String::as_str).trim().trim_matches('/');

    if folder.is_empty() { default.into() } else { folder.into() }
}

const QA_RULES: &str = "Answer the question below from the notes in this vault. \
The passages after it were already found by searching the whole vault, so answer from them without searching again. \
Open a note they come from only when a passage is cut short. \
Search the vault yourself only when the passages plainly do not hold the answer or none are given. Do not change any file. \
Name every note you rely on as a link, like [[Projects/Plan]]. \
If the vault does not hold the answer, say so.";

/// The prompt for the agent, built from the passages that were found.
fn ask_with_passages(call: &Call, passages: &[Value], notice: &str) -> Value {
    let mut sources: Vec<&str> = Vec::new();
    let mut prompt = format!("{QA_RULES}\n\nQuestion: {}\n", call.message.trim());

    for passage in passages {
        let path = passage["path"].as_str().unwrap_or_default();
        let heading = passage["heading"].as_str().filter(|heading| !heading.is_empty());

        if !sources.contains(&path) {
            sources.push(path);
        }

        prompt.push_str(&format!(
            "\n--- {path}{}\n{}\n",
            heading.map_or(String::new(), |heading| format!(", under \"{heading}\"")),
            passage["text"].as_str().unwrap_or_default()
        ));
    }

    let mut actions = vec![json!({
        "type": "chat",
        "prompt": prompt,
        "label": call.message,
        "readonly": true,
        "sources": sources
    })];

    if !notice.is_empty() {
        actions.push(json!({ "type": "status", "message": notice }));
    }

    json!({ "actions": actions })
}

/// Passages found by meaning and by words, taken in turn, each one once.
fn merged(by_meaning: Vec<Value>, by_words: &[Value]) -> Vec<Value> {
    let mut merged: Vec<Value> = Vec::new();
    let mut words = by_words.iter().cloned();
    let mut meaning = by_meaning.into_iter();

    loop {
        let pair = [meaning.next(), words.next()];

        if pair.iter().all(Option::is_none) || merged.len() >= 10 {
            return merged;
        }

        for passage in pair.into_iter().flatten() {
            let seen = merged.iter().any(|known| known["path"] == passage["path"] && known["heading"] == passage["heading"]);

            if !seen {
                merged.push(passage);
            }
        }
    }
}

/// Finds the passages that fit the question, then asks the agent to answer from them.
fn answer_from_vault(call: &Call) -> Value {
    // A failed search still gets an answer: the agent can search on its own.
    let words = |response: Option<&Response>| -> Vec<Value> {
        response
            .filter(|response| response.ok)
            .and_then(|response| response.value["passages"].as_array().cloned())
            .unwrap_or_default()
    };

    match call.state["step"].as_str() {
        None => {
            let mut requests = vec![json!({
                "type": "retrieve",
                "query": call.message,
                "limit": 8,
                // Old answers and prompt texts would be found as if they were notes.
                "exclude": [folder(call, "folder", "Chats"), folder(call, "prompts", "Prompts")]
            })];

            // shortcut: without a key these come back unused, ask Glyphary whether a secret is set once it can tell.
            requests.extend(index::search_requests(call));
            json!({ "requests": requests, "state": { "step": "found" } })
        }
        Some("found") => {
            let by_words = words(call.responses.first());

            match index::nearest(call, call.responses.get(1..).unwrap_or(&[]), 8) {
                Ok(hits) => {
                    let mut paths: Vec<&Value> = Vec::new();

                    for hit in &hits {
                        if !paths.contains(&&hit["path"]) {
                            paths.push(&hit["path"]);
                        }
                    }

                    json!({
                        "requests": paths.iter().map(|path| json!({ "type": "readNote", "path": path })).collect::<Vec<_>>(),
                        "state": { "step": "read", "hits": hits, "words": by_words }
                    })
                }
                // No key means keywords were the choice, which needs no notice.
                Err(error) if index::no_key(&error) => ask_with_passages(call, &by_words, ""),
                Err(error) => ask_with_passages(call, &by_words, &format!("Searched by keywords: {error}")),
            }
        }
        Some("read") => {
            let hits = call.state["hits"].as_array().cloned().unwrap_or_default();
            let by_words = call.state["words"].as_array().cloned().unwrap_or_default();

            ask_with_passages(call, &merged(index::hit_passages(&hits, &call.responses), &by_words), "")
        }
        _ => ask_with_passages(call, &words(call.responses.first()), ""),
    }
}

/// Asks a question about the selected text.
fn ask(call: &Call) -> Value {
    if call.state["step"].is_null() {
        return json!({
            "requests": [{ "type": "prompt", "title": "Ask about the selection", "message": "", "value": "", "pattern": "" }],
            "state": { "step": "asked" }
        });
    }

    let question = call
        .responses
        .first()
        .filter(|response| response.ok)
        .and_then(|response| response.value.as_str())
        .unwrap_or("")
        .trim();

    if question.is_empty() {
        return json!({ "actions": [] });
    }

    json!({ "actions": [{
        "type": "chat",
        "panel": "chat",
        "prompt": prompt(question, call.note.as_ref()),
        "label": question
    }] })
}

/// A file name from the first message: letters, digits, and single spaces.
fn slug(text: &str) -> String {
    let words: Vec<String> = text
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(String::from)
        .collect();
    let slug: String = words.join(" ").chars().take(40).collect();

    if slug.is_empty() { "Chat".into() } else { slug.trim().to_string() }
}

/// `Chats/2026-11-24 0705 Summarize this note.md`, from an ISO timestamp.
fn chat_path(folder: &str, chat: &Chat) -> String {
    let folder = folder.trim().trim_matches('/');
    let folder = if folder.is_empty() { "Chats" } else { folder };
    let stamp: String = chat.started.chars().take(16).filter(|c| *c != ':').collect();
    let first = chat.messages.first().map_or("", |message| message.text.as_str());

    format!("{folder}/{} {}.md", stamp.replace('T', " "), slug(first))
}

fn transcript(chat: &Chat) -> String {
    let title = slug(chat.messages.first().map_or("", |message| message.text.as_str()));
    let turns: Vec<String> = chat
        .messages
        .iter()
        .map(|message| {
            let speaker = if message.role == "user" { "You" } else { "Agent" };

            format!("**{speaker}**\n\n{}", message.text.trim())
        })
        .collect();

    format!("# {title}\n\n{}\n", turns.join("\n\n"))
}

fn respond(call: &Call) -> Value {
    let on = |setting: &str| call.settings.get(setting).is_some_and(|value| value == "true");

    match (call.event.as_str(), &call.chat) {
        ("command" | "menu", _) if call.id == "prompt" => run_prompt(call),
        ("command", _) if call.id == "index" => index::run(call),
        ("menu", _) if call.id == "ask" => ask(call),
        ("chat", _) if call.mode == "qa" => answer_from_vault(call),
        ("chat", _) => {
            let note = call.note.as_ref().filter(|_| on("context"));

            json!({ "actions": [{ "type": "chat", "prompt": prompt(&call.message, note) }] })
        }
        ("reply", Some(chat)) if on("save") => {
            let folder = call.settings.get("folder").map_or("", String::as_str);
            let path = chat_path(folder, chat);

            // Glyphary refuses to overwrite the note that is open in the editor.
            if call.note.as_ref().is_some_and(|note| note.path == path) {
                return json!({ "actions": [] });
            }

            json!({ "actions": [{ "type": "writeNote", "path": path, "markdown": transcript(chat) }] })
        }
        _ => json!({ "actions": [] }),
    }
}

fn reply(input: &[u8]) -> String {
    match serde_json::from_slice::<Call>(input) {
        Ok(call) => respond(&call),
        Err(error) => status(&error.to_string()),
    }
    .to_string()
}

#[no_mangle]
pub extern "C" fn alloc(length: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(length.max(1));
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

/// Returns a pointer to `[u32 little-endian length][UTF-8 bytes]`.
#[no_mangle]
pub unsafe extern "C" fn transform(pointer: *const u8, length: usize) -> *mut u8 {
    let output = reply(std::slice::from_raw_parts(pointer, length));
    let mut buffer = Vec::with_capacity(output.len() + 4);
    buffer.extend_from_slice(&(output.len() as u32).to_le_bytes());
    buffer.extend_from_slice(output.as_bytes());
    let output_pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    output_pointer
}

// Glyphary starts a fresh instance for every call, so memory is reclaimed when
// the instance is dropped.
#[no_mangle]
pub extern "C" fn dealloc(_pointer: *mut u8, _length: usize) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat() -> Chat {
        Chat {
            started: "2026-11-24T07:05:21.313Z".into(),
            messages: vec![
                Message { role: "user".into(), text: "Summarize: this note!".into() },
                Message { role: "assistant".into(), text: "It is about plans.\n".into() },
            ],
        }
    }

    #[test]
    fn names_the_open_note_and_selection() {
        let note = Note { path: "Projects/Plan.md".into(), selection: Some(" ship it ".into()) };

        assert_eq!(prompt("Why?", None), "Why?");
        assert_eq!(
            prompt("Why?", Some(&note)),
            "Why?\n\n[Glyphary: the open note is `Projects/Plan.md`. The selected text is:\n\nship it]"
        );
    }

    #[test]
    fn fills_a_prompt_note() {
        let note = Note { path: "Plan.md".into(), selection: Some(" ship it ".into()) };

        assert_eq!(
            fill("---\ntitle: x\n---\nFix {selection} in {note}\n", Some(&note)),
            "Fix ship it in Plan.md"
        );
        assert_eq!(
            fill("Summarize.", Some(&note)),
            "Summarize.\n\n[Glyphary: the open note is `Plan.md`. The selected text is:\n\nship it]"
        );
    }

    #[test]
    fn saves_a_chat_under_a_readable_name() {
        assert_eq!(chat_path(" /Chats/ ", &chat()), "Chats/2026-11-24 0705 Summarize this note.md");
        assert_eq!(chat_path("", &chat()), "Chats/2026-11-24 0705 Summarize this note.md");
        assert_eq!(
            transcript(&chat()),
            "# Summarize this note\n\n**You**\n\nSummarize: this note!\n\n**Agent**\n\nIt is about plans.\n"
        );
    }
}
