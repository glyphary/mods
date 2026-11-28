//! Tag Rename, a Glyphary plugin for runtime `glyphary-wasm-host@1`.
//!
//! It renames a tag and its sub-tags in every note. The conversation with the
//! user takes several rounds, and a module keeps nothing between rounds, so
//! each reply returns a `state` that Glyphary hands back with the next call.

use serde::Deserialize;
use serde_json::{json, Value};

/// Notes rewritten in one run. A whole run has to fit in one round of answers.
const BATCH: usize = 400;
/// The characters Glyphary accepts in a tag, as a pattern for the prompt.
const TAG_PATTERN: &str = r"#?[\p{L}\p{N}_/-]+";

#[derive(Deserialize)]
struct Call {
    event: String,
    note: Option<Note>,
    /// The tag whose menu was opened, for the "menu" event.
    tag: Option<String>,
    #[serde(default)]
    state: Value,
    responses: Vec<Response>,
}

#[derive(Deserialize)]
struct Note {
    path: String,
    markdown: Option<String>,
}

#[derive(Deserialize)]
struct Response {
    ok: bool,
    #[serde(default)]
    value: Value,
}

fn status(message: impl Into<String>) -> Value {
    json!({ "actions": [{ "type": "status", "message": message.into() }] })
}

fn is_tag_char(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '/' | '-')
}

/// The renamed form of `tag`, when it is `old` or one of its sub-tags.
fn renamed(tag: &str, old: &str, new: &str) -> Option<String> {
    let lower = tag.to_lowercase();

    if lower == old {
        return Some(new.to_string());
    }

    lower
        .strip_prefix(old)
        .filter(|rest| rest.starts_with('/'))
        // Lowercasing can change a letter's byte length, so the slice is checked.
        .and_then(|_| tag.get(old.len()..))
        .map(|rest| format!("{new}{rest}"))
}

/// Rewrites the tags on one line. `bare` also accepts tags written without a
/// `#`, which is how frontmatter lists them.
fn rename_in_line(line: &str, old: &str, new: &str, bare: bool) -> String {
    let mut output = String::with_capacity(line.len());
    let mut rest = line;
    let mut previous = ' ';

    while let Some(character) = rest.chars().next() {
        let hash = character == '#';
        let starts = previous.is_whitespace() || matches!(previous, '(' | '[' | ',' | '"' | '\'');
        let body = if hash { &rest[1..] } else { rest };
        let length = body.find(|c: char| !is_tag_char(c)).unwrap_or(body.len());
        let candidate = starts && length > 0 && (hash || (bare && is_tag_char(character)));

        if let Some(replacement) = candidate.then(|| renamed(&body[..length], old, new)).flatten() {
            if hash {
                output.push('#');
            }

            output.push_str(&replacement);
            rest = &body[length..];
            previous = 'a';
            continue;
        }

        // A word that is not the tag is copied whole, so its tail is never
        // mistaken for the start of a tag.
        let skip = if candidate && !hash { length } else { character.len_utf8() };

        output.push_str(&rest[..skip]);
        previous = rest[..skip].chars().last().unwrap_or(' ');
        rest = &rest[skip..];
    }

    output
}

/// Renames inline `#tags` outside code fences, and the entries of the
/// frontmatter `tags:` property.
fn rename_in_note(markdown: &str, old: &str, new: &str) -> String {
    let mut in_frontmatter = false;
    let mut in_tags = false;
    let mut in_fence = false;
    let mut lines = Vec::new();

    for (index, line) in markdown.split('\n').enumerate() {
        let trimmed = line.trim();

        if trimmed == "---" && (index == 0 || in_frontmatter) {
            in_frontmatter = index == 0;
            in_tags = false;
            lines.push(line.to_string());
            continue;
        }

        if in_frontmatter {
            let key = trimmed.to_lowercase();
            let starts_tags = key.starts_with("tags:") || key.starts_with("tag:");

            // A list under `tags:` runs until the next property.
            in_tags = starts_tags || (in_tags && (trimmed.starts_with('-') || trimmed.is_empty()));

            let value = if starts_tags { line.find(':').map_or(0, |colon| colon + 1) } else { 0 };

            lines.push(if in_tags {
                format!("{}{}", &line[..value], rename_in_line(&line[value..], old, new, true))
            } else {
                line.to_string()
            });
            continue;
        }

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }

        lines.push(if in_fence { line.to_string() } else { rename_in_line(line, old, new, false) });
    }

    lines.join("\n")
}

fn tag_entries(value: &Value) -> Vec<(&str, Vec<&str>)> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let paths = entry["paths"].as_array()?.iter().filter_map(Value::as_str).collect();

            Some((entry["tag"].as_str()?, paths))
        })
        .collect()
}

fn ask_name(tag: &str) -> Value {
    json!({
        "requests": [
            {
                "type": "prompt",
                "title": format!("Rename #{tag}"),
                "message": "New name, for the tag and its sub-tags",
                "value": tag,
                "pattern": TAG_PATTERN
            },
            { "type": "listTags" }
        ],
        "state": { "step": "name", "tag": tag }
    })
}

/// Reads every note that carries the tag, after a warning when the new name
/// already exists and the two tags would become one.
fn read_notes(call: &Call, old: &str) -> Value {
    let [name, tags] = call.responses.as_slice() else {
        return status("Tag rename: unexpected answer");
    };

    if !name.ok {
        return status("Tag rename cancelled");
    }

    let new = name.value.as_str().unwrap_or_default().trim_matches(['#', '/']).to_string();
    let new_lower = new.to_lowercase();

    if new.is_empty() || new_lower == old {
        return status("Tag unchanged");
    }

    let entries = tag_entries(&tags.value);
    let open = call.note.as_ref().map(|note| note.path.as_str());
    let mut paths: Vec<&str> = entries
        .iter()
        .filter(|(tag, _)| renamed(tag, old, old).is_some())
        .flat_map(|(_, paths)| paths.iter().copied())
        // The open note is rewritten in the editor, from the text sent with the call.
        .filter(|path| Some(*path) != open)
        .collect();

    paths.sort_unstable();
    paths.dedup();

    let total = paths.len();
    let merges = entries.iter().any(|(tag, _)| renamed(tag, &new_lower, &new_lower).is_some());
    let mut requests: Vec<Value> = paths
        .into_iter()
        .take(BATCH)
        .map(|path| json!({ "type": "readNote", "path": path }))
        .collect();

    if merges {
        requests.insert(
            0,
            json!({
                "type": "confirm",
                "title": "Merge tags",
                "message": format!("#{new} already exists. Renaming #{old} will merge the two tags, and this cannot be undone."),
                "danger": true
            }),
        );
    }

    json!({
        "requests": requests,
        "status": format!("Renaming #{old} to #{new}"),
        "state": { "step": "apply", "tag": old, "new": new, "confirm": merges, "left": total.saturating_sub(BATCH) }
    })
}

fn apply(call: &Call, old: &str) -> Value {
    let new = call.state["new"].as_str().unwrap_or_default();
    let confirmed = call.state["confirm"].as_bool().unwrap_or(false);
    let mut responses = call.responses.iter();

    if confirmed && !responses.next().is_some_and(|response| response.ok) {
        return status("Tag rename cancelled");
    }

    let mut actions: Vec<Value> = responses
        .filter(|response| response.ok)
        .filter_map(|response| {
            let markdown = response.value["markdown"].as_str()?;
            let next = rename_in_note(markdown, old, new);

            (next != markdown).then(|| {
                json!({ "type": "writeNote", "path": response.value["path"], "markdown": next })
            })
        })
        .collect();

    if let Some(markdown) = call.note.as_ref().and_then(|note| note.markdown.as_deref()) {
        let next = rename_in_note(markdown, old, new);

        if next != markdown {
            actions.push(json!({ "type": "replaceDocument", "markdown": next }));
        }
    }

    let left = call.state["left"].as_u64().unwrap_or(0);
    let more = if left > 0 { format!(". {left} notes are left, run it again") } else { String::new() };

    actions.push(json!({
        "type": "status",
        "message": format!("Renamed #{old} to #{new} in {} note(s){more}", actions.len())
    }));
    json!({ "actions": actions })
}

fn run(call: Call) -> Value {
    let tag = call.state["tag"].as_str().unwrap_or_default().to_lowercase();

    match call.state["step"].as_str() {
        Some("pick") => {
            let options: Vec<&str> = call
                .responses
                .first()
                .map(|response| tag_entries(&response.value))
                .unwrap_or_default()
                .into_iter()
                .map(|(tag, _)| tag)
                .collect();

            if options.is_empty() {
                return status("This vault has no tags");
            }

            json!({
                "requests": [{ "type": "pick", "title": "Rename which tag?", "options": options }],
                "state": { "step": "picked" }
            })
        }
        Some("picked") => match call.responses.first().filter(|response| response.ok) {
            Some(picked) => ask_name(picked.value.as_str().unwrap_or_default()),
            None => status("Tag rename cancelled"),
        },
        Some("name") => read_notes(&call, &tag),
        Some("apply") => apply(&call, &tag),
        // The first round: a tag's menu names the tag, the palette command asks.
        _ => match call.tag.as_deref().filter(|_| call.event == "menu") {
            Some(tag) => ask_name(&tag.to_lowercase()),
            None => json!({ "requests": [{ "type": "listTags" }], "state": { "step": "pick" } }),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::rename_in_note;

    #[test]
    fn renames_tags_and_sub_tags_but_not_lookalikes() {
        let note = "---\ntags: [work, work/urgent, homework]\naliases:\n  - work\n---\n# work\nA #work item, (#Work/Urgent) and #workshop.\nurl#work stays\n```\n#work\n```\n";
        let expected = "---\ntags: [job, job/urgent, homework]\naliases:\n  - work\n---\n# work\nA #job item, (#job/Urgent) and #workshop.\nurl#work stays\n```\n#work\n```\n";

        assert_eq!(rename_in_note(note, "work", "job"), expected);
    }

    #[test]
    fn renames_a_frontmatter_list() {
        let note = "---\ntags:\n  - work\n  - \"work/a\"\ntitle: work\n---\nbody";

        assert_eq!(
            rename_in_note(note, "work", "job"),
            "---\ntags:\n  - job\n  - \"job/a\"\ntitle: work\n---\nbody"
        );
    }
}
// ---- Fixed ABI: do not edit below this line ----

fn reply(input: &[u8]) -> String {
    match serde_json::from_slice::<Call>(input) {
        Ok(call) => run(call).to_string(),
        Err(error) => json!({ "actions": [{ "type": "status", "message": error.to_string() }] })
            .to_string(),
    }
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
