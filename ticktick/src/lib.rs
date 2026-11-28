//! TickTick Tasks, a Glyphary plugin for runtime `glyphary-wasm-host@1`.
//!
//! It fetches the open tasks of every list from TickTick's Open API and keeps
//! them as a checklist in one note. The token never reaches this module: the request
//! names it as `{{secret:token}}` and Glyphary fills it in when sending.

use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

const API: &str = "https://api.ticktick.com/open/v1/project";
/// The store key holding the checklist written last, so an unchanged list
/// does not rewrite the note.
const LAST: &str = "last";

#[derive(Deserialize)]
struct Call {
    event: String,
    note: Option<Note>,
    #[serde(default)]
    settings: HashMap<String, String>,
    #[serde(default)]
    state: Value,
    responses: Vec<Response>,
}

#[derive(Deserialize)]
struct Note {
    path: String,
}

#[derive(Deserialize)]
struct Response {
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: String,
}

fn status(message: impl Into<String>) -> Value {
    json!({ "actions": [{ "type": "status", "message": message.into() }] })
}

/// One checklist line per task, soonest due date first and undated last.
fn checklist(tasks: &[Value]) -> String {
    let mut lines: Vec<(String, String)> = tasks
        .iter()
        .filter_map(|task| {
            let title = task["title"].as_str()?.trim();
            // "2026-03-05T00:00:00.000+0000" sorts and reads fine as its date.
            let due = task["dueDate"].as_str().and_then(|date| date.get(..10)).unwrap_or_default();
            let suffix = if due.is_empty() { String::new() } else { format!(" (due {due})") };

            // A title is a single line of a list, whatever the service sent.
            Some((
                if due.is_empty() { "9999".to_string() } else { due.to_string() },
                format!("- [ ] {}{suffix}", title.replace(['\n', '\r'], " ")),
            ))
        })
        .collect();

    lines.sort();
    lines.into_iter().map(|(_, line)| line).collect::<Vec<_>>().join("\n")
}

fn get(url: String) -> Value {
    json!({
        "type": "http",
        "method": "GET",
        "url": url,
        "headers": { "Authorization": "Bearer {{secret:token}}" }
    })
}

/// The JSON body of an answer with status 200, or the reason there is none.
fn body(response: &Response) -> Result<Value, String> {
    if !response.ok {
        return Err(response.error.clone());
    }

    match response.value["status"].as_u64().unwrap_or(0) {
        200 => serde_json::from_str(response.value["body"].as_str().unwrap_or_default())
            .map_err(|_| "the answer was not JSON".to_string()),
        401 | 403 => Err("the token was refused. Set it again in Settings, Plugins.".into()),
        code => Err(format!("status {code}")),
    }
}

fn list_projects() -> Value {
    json!({
        "requests": [get(API.to_string()), { "type": "storeGet", "key": LAST }],
        "state": { "step": "projects" }
    })
}

/// Asks for the open tasks of every list. TickTick returns them per project,
/// and the inbox is a project of its own that the project list leaves out.
fn list_tasks(call: &Call) -> Value {
    let [projects, last] = call.responses.as_slice() else {
        return status("TickTick: unexpected answer");
    };
    let projects = match body(projects) {
        Ok(projects) => projects,
        Err(reason) => return status(format!("TickTick: {reason}")),
    };
    let mut requests = vec![get(format!("{API}/inbox/data"))];

    requests.extend(
        projects
            .as_array()
            .into_iter()
            .flatten()
            .filter(|project| project["closed"].as_bool() != Some(true))
            .filter_map(|project| project["id"].as_str())
            // An id is placed in a URL, so anything but a plain id is skipped.
            .filter(|id| id.chars().all(|character| character.is_ascii_alphanumeric()))
            .take(200)
            .map(|id| get(format!("{API}/{id}/data"))),
    );

    json!({
        "requests": requests,
        "status": "TickTick: fetching tasks",
        "state": { "step": "fetched", "last": last.value }
    })
}

/// Turns the answers into a checklist, and stores it when it changed.
fn fetched(call: &Call) -> Value {
    let answers: Vec<Result<Value, String>> = call.responses.iter().map(body).collect();
    let tasks: Vec<Value> = answers
        .iter()
        .flatten()
        .flat_map(|data| data["tasks"].as_array().cloned().unwrap_or_default())
        .collect();

    // One list that fails, such as an inbox this account does not expose,
    // should not hide the others. Nothing at all is a failure worth reporting.
    if let (true, Some(Err(reason))) = (answers.iter().all(Result::is_err), answers.last()) {
        return status(format!("TickTick: {reason}"));
    }

    let list = checklist(&tasks);

    if call.state["last"].as_str() == Some(list.as_str()) {
        return status(format!("TickTick: {} open tasks, no change", tasks.len()));
    }

    json!({
        "requests": [{ "type": "storeSet", "key": LAST, "value": list }],
        "state": { "step": "stored", "list": list, "count": tasks.len() }
    })
}

fn write(call: &Call) -> Value {
    let path = call.settings.get("note").map(String::as_str).unwrap_or("TickTick.md");
    let list = call.state["list"].as_str().unwrap_or_default();
    let count = call.state["count"].as_u64().unwrap_or(0);

    // Glyphary does not let a plugin overwrite the note in the editor. The
    // list is stored, so the panel is current and the next sync writes it.
    if call.note.as_ref().is_some_and(|note| note.path == path) {
        return status(format!("TickTick: {count} open tasks. Close {path} to update it."));
    }

    json!({
        "actions": [
            {
                "type": "writeNote",
                "path": path,
                "markdown": format!("# TickTick\n\n{}\n", if list.is_empty() { "No open tasks." } else { list })
            },
            { "type": "status", "message": format!("TickTick: {count} open tasks") }
        ]
    })
}

fn run(call: Call) -> Value {
    // The panel shows what the last sync stored and never goes to the network,
    // because Glyphary draws panels often.
    if call.event == "panel" {
        return match call.responses.first() {
            None => json!({ "requests": [{ "type": "storeGet", "key": LAST }] }),
            Some(last) => {
                let body = match last.value.as_str() {
                    None => "Nothing synced yet.",
                    Some("") => "No open tasks.",
                    Some(list) => list,
                };

                json!({ "panel": { "markdown": format!("## Open tasks\n{body}\n\n[Sync now](command:sync)") } })
            }
        };
    }

    match call.state["step"].as_str() {
        Some("projects") => list_tasks(&call),
        Some("fetched") => fetched(&call),
        Some("stored") => write(&call),
        _ => list_projects(),
    }
}

#[cfg(test)]
mod tests {
    use super::checklist;
    use serde_json::json;

    #[test]
    fn lists_tasks_by_due_date_with_undated_last() {
        let tasks = [
            json!({ "title": "Later", "dueDate": "2026-03-09T00:00:00.000+0000" }),
            json!({ "title": "No date" }),
            json!({ "title": "Two\nlines", "dueDate": "2026-03-05T00:00:00.000+0000" }),
            json!({ "id": "untitled" }),
        ];

        assert_eq!(
            checklist(&tasks),
            "- [ ] Two lines (due 2026-03-05)\n- [ ] Later (due 2026-03-09)\n- [ ] No date"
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
