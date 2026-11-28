//! The plugin's own index for searching the vault by meaning.
//!
//! The plugin asks an embedding service for one vector per passage and keeps
//! the vectors in its store, one entry per note, beside the note's checksum and
//! the time it was last changed. Glyphary takes no part beyond
//! carrying the requests: the key is a secret setting it places in the header,
//! and the service's host is one the manifest declares.

use crate::{folder, status, Call, Response};
use serde_json::{json, Value};
use std::collections::HashMap;

const SHARDS: &str = "0123456789abcdef";
const DIMENSIONS: usize = 256;
const PASSAGE_CHARS: usize = 1_500;
const NOTES_PER_ROUND: usize = 240;
// Kept low so one round stays inside a new account's rate limit.
const PASSAGES_PER_ROUND: usize = 1_000;
const PASSAGES_PER_REQUEST: usize = 100;
const PASSAGES_PER_NOTE: usize = 200;
/// A call gets 64 rounds. The index stops early and is resumed by running it again.
const ROUND_BUDGET: u64 = 56;
const DEFAULT_MODEL: &str = "text-embedding-3-small";
const DEFAULT_URL: &str = "https://api.openai.com/v1/embeddings";

pub(crate) fn model(call: &Call) -> &str {
    match call.settings.get("embedding_model").map_or("", |model| model.trim()) {
        "" => DEFAULT_MODEL,
        model => model,
    }
}

/// Whether a request failed because no key is saved. The plugin cannot see the
/// key, so Glyphary's refusal to fill it in is the only sign, and it is what
/// keeps the search to keywords.
pub(crate) fn no_key(error: &str) -> bool {
    error.contains("secret embedding_key is not set")
}

/// The note body as `(heading, text)` passages. Frontmatter is left out.
pub(crate) fn passages(markdown: &str) -> Vec<(String, String)> {
    let body = markdown
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(markdown, |(_, body)| body);
    let mut found: Vec<(String, String)> = Vec::new();
    let mut heading = String::new();
    let mut text = String::new();
    let mut fenced = false;
    let mut paragraph_end = false;
    let mut flush = |heading: &str, text: &mut String| {
        if !text.trim().is_empty() {
            found.push((heading.to_string(), text.trim().to_string()));
        }

        text.clear();
    };

    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }

        let title = line.trim_start_matches('#');
        let level = line.len() - title.len();

        if !fenced && (1..=6).contains(&level) && title.starts_with(' ') {
            flush(&heading, &mut text);
            heading = title.trim().to_string();
            continue;
        }

        // A long section is cut between paragraphs, or mid-paragraph when one
        // paragraph alone is too long.
        if text.len() + line.len() > PASSAGE_CHARS && (paragraph_end || text.len() > PASSAGE_CHARS) {
            flush(&heading, &mut text);
        }

        paragraph_end = line.trim().is_empty();
        text.push_str(line);
        text.push('\n');
    }

    flush(&heading, &mut text);
    found.truncate(PASSAGES_PER_NOTE);
    found
}

/// FNV-1a, which is enough to tell whether a note changed.
pub(crate) fn hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;

    for byte in text.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }

    format!("{hash:016x}")
}

/// The store lists at most 5000 keys per prefix, so notes are spread over 16.
fn key(path: &str) -> String {
    format!("n:{}:{path}", &hash(path)[15..])
}

fn shard_lists() -> Vec<Value> {
    SHARDS.chars().map(|shard| json!({ "type": "storeList", "prefix": format!("n:{shard}:") })).collect()
}

/// A unit vector as one signed byte per dimension, in hex.
pub(crate) fn pack(vector: &[f64]) -> String {
    let norm = vector.iter().map(|value| value * value).sum::<f64>().sqrt().max(f64::EPSILON);

    vector.iter().map(|value| format!("{:02x}", ((value / norm) * 127.0).round() as i8 as u8)).collect()
}

fn unpack(hex: &str) -> Vec<i8> {
    (0..hex.len() / 2)
        .filter_map(|index| u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok())
        .map(|byte| byte as i8)
        .collect()
}

fn similarity(left: &[i8], right: &[i8]) -> i32 {
    left.iter().zip(right).map(|(a, b)| i32::from(*a) * i32::from(*b)).sum()
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);

    name.strip_suffix(".md").unwrap_or(name)
}

pub(crate) fn embed_request(call: &Call, inputs: &[String]) -> Value {
    let url = call.settings.get("embedding_url").map_or("", |url| url.trim());

    json!({
        "type": "http",
        "method": "POST",
        "url": if url.is_empty() { DEFAULT_URL } else { url },
        "headers": {
            "Authorization": "Bearer {{secret:embedding_key}}",
            "Content-Type": "application/json"
        },
        "body": json!({ "model": model(call), "input": inputs, "dimensions": DIMENSIONS }).to_string()
    })
}

/// The packed vectors of one answer, in the order the inputs were sent.
pub(crate) fn embedded(response: Option<&Response>) -> Result<Vec<String>, String> {
    let response = response.ok_or("the embedding service gave no answer")?;

    if !response.ok {
        return Err(response.error.clone());
    }

    let code = response.value["status"].as_u64().unwrap_or(0);
    let body = response.value["body"].as_str().unwrap_or("");

    if code != 200 {
        let detail: String = body.chars().filter(|character| !character.is_control()).take(120).collect();

        return Err(format!("the embedding service answered {code}: {detail}"));
    }

    let parsed: Value = serde_json::from_str(body).map_err(|_| "the embedding service sent no JSON")?;
    let mut entries: Vec<&Value> = parsed["data"].as_array().into_iter().flatten().collect();

    entries.sort_by_key(|entry| entry["index"].as_u64().unwrap_or(0));
    Ok(entries
        .iter()
        .map(|entry| {
            let vector: Vec<f64> = entry["embedding"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();

            pack(&vector)
        })
        .collect())
}

// ---- building the index

/// A note's path and when it was last changed, which an older Glyphary leaves out.
type Listed = (String, Option<u64>);

fn indexable(call: &Call, list: &Value) -> Vec<Listed> {
    let skipped = [folder(call, "folder", "Chats"), folder(call, "prompts", "Prompts")];
    let mut paths: Vec<Listed> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|note| Some((note["path"].as_str()?, note["modified"].as_u64())))
        // Old answers and prompt texts would be found as if they were notes.
        .filter(|(path, _)| !skipped.iter().any(|folder| path.starts_with(&format!("{folder}/"))))
        .filter(|(path, _)| path.len() <= 180)
        .map(|(path, modified)| (path.to_string(), modified))
        .collect();

    paths.sort();
    paths
}

fn list(call: &Call) -> Vec<Listed> {
    indexable(call, call.responses.first().map_or(&Value::Null, |response| &response.value))
}

/// Reads the next notes, or wraps up. `writes` are store requests that ride along.
/// `known` maps an indexed path to its `[checksum, modified]`.
fn advance(call: &Call, paths: &[Listed], after: &str, known: &Value, mut writes: Vec<Value>) -> Value {
    let batch: Vec<&String> = paths
        .iter()
        .filter(|(path, _)| path.as_str() > after)
        // A note unchanged since it was indexed is not even read.
        .filter(|(path, modified)| modified.is_none() || known[path.as_str()][1].as_u64() != *modified)
        .map(|(path, _)| path)
        .take(NOTES_PER_ROUND)
        .collect();
    let done = batch.first().map_or(paths.len(), |first| paths.iter().filter(|(path, _)| path < *first).count());
    let progress = format!("Indexing the vault: {done} of {} notes", paths.len());

    if batch.is_empty() {
        writes.push(json!({ "type": "storeSet", "key": "meta", "value": "{}" }));

        return json!({ "requests": writes, "state": { "step": "finish", "done": done }, "status": progress });
    }

    if call.round >= ROUND_BUDGET {
        writes.push(json!({ "type": "storeSet", "key": "meta", "value": json!({ "after": after }).to_string() }));

        return json!({
            "requests": writes,
            "state": { "step": "pause", "done": done, "total": paths.len() },
            "status": progress
        });
    }

    let mut requests = vec![json!({ "type": "listNotes" })];

    requests.extend(batch.iter().map(|path| json!({ "type": "readNote", "path": path })));
    requests.extend(writes);
    json!({
        "requests": requests,
        "state": { "step": "notes", "batch": batch, "after": after, "known": known },
        "status": progress
    })
}

/// The `index` command: embeds every note that is new or changed.
pub(crate) fn run(call: &Call) -> Value {
    let state = &call.state;
    let done = state["done"].as_u64().unwrap_or(0) as usize;

    match state["step"].as_str() {
        None => {
            let mut requests = vec![json!({ "type": "listNotes" }), json!({ "type": "storeGet", "key": "meta" })];

            requests.extend(shard_lists());
            json!({ "requests": requests, "state": { "step": "begin" }, "status": "Checking the vault index" })
        }
        Some("begin") => {
            let paths = list(call);
            let meta = call.responses.get(1).and_then(|response| response.value.as_str()).unwrap_or("{}");
            let after = serde_json::from_str::<Value>(meta).ok().map_or(String::new(), |meta| {
                meta["after"].as_str().unwrap_or("").to_string()
            });
            let mut known = serde_json::Map::new();
            let mut deletes = Vec::new();

            for entry in call.responses.iter().skip(2).flat_map(|response| response.value.as_array().into_iter().flatten()) {
                let stored_key = entry["key"].as_str().unwrap_or("");
                let path = stored_key.get(4..).unwrap_or("");
                let note: Value = serde_json::from_str(entry["value"].as_str().unwrap_or("")).unwrap_or(Value::Null);

                if paths.binary_search_by(|(candidate, _)| candidate.as_str().cmp(path)).is_err() {
                    // The note was deleted, renamed, or moved into a skipped folder.
                    deletes.push(json!({ "type": "storeDelete", "key": stored_key }));
                } else if note["m"] == model(call) {
                    known.insert(path.to_string(), json!([note["h"], note["t"]]));
                }
            }

            // A cursor from a paused run is only good while its notes are still indexed.
            let after = if known.is_empty() { String::new() } else { after };

            advance(call, &paths, &after, &Value::Object(known), deletes)
        }
        Some("notes") => {
            let batch: Vec<&str> = state["batch"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let mut pending = Vec::new();
            let mut inputs: Vec<String> = Vec::new();
            let mut writes = Vec::new();
            let mut after = state["after"].as_str().unwrap_or("").to_string();
            let paths = list(call);
            let modified: HashMap<&str, Option<u64>> =
                paths.iter().map(|(path, modified)| (path.as_str(), *modified)).collect();

            for (path, response) in batch.iter().zip(call.responses.iter().skip(1)) {
                let markdown = response.value["markdown"].as_str().unwrap_or("");
                let digest = hash(markdown);
                let changed = modified.get(path).copied().flatten();

                // shortcut: a note touched without a change of text is read again on every run, rewrite its entry with the new time if that gets slow.
                if response.ok && state["known"][*path][0] != digest.as_str() {
                    let found = passages(markdown);

                    if !inputs.is_empty() && inputs.len() + found.len() > PASSAGES_PER_ROUND {
                        break;
                    }

                    if found.is_empty() {
                        writes.push(json!({
                            "type": "storeSet",
                            "key": key(path),
                            "value": json!({ "h": digest, "t": changed, "m": model(call), "p": [] }).to_string()
                        }));
                    } else {
                        // A service rejects an input over its token limit, so long passages are cut.
                        inputs.extend(found.iter().map(|(heading, text)| {
                            format!("{}\n{heading}\n{text}", stem(path)).chars().take(6_000).collect::<String>()
                        }));
                        pending.push(json!({
                            "path": path,
                            "h": digest,
                            "t": changed,
                            "heads": found.iter().map(|(heading, _)| heading).collect::<Vec<_>>()
                        }));
                    }
                }

                after = path.to_string();
            }

            if inputs.is_empty() {
                return advance(call, &paths, &after, &state["known"], writes);
            }

            let mut requests = vec![json!({ "type": "listNotes" })];

            requests.extend(inputs.chunks(PASSAGES_PER_REQUEST).map(|chunk| embed_request(call, chunk)));
            requests.extend(writes);
            json!({
                "requests": requests,
                "state": {
                    "step": "vectors",
                    "pending": pending,
                    "sent": inputs.len().div_ceil(PASSAGES_PER_REQUEST),
                    "after": after,
                    "known": state["known"]
                },
                "status": format!("Indexing the vault: sending {} passages", inputs.len())
            })
        }
        Some("vectors") => {
            let sent = state["sent"].as_u64().unwrap_or(0) as usize;
            let mut vectors = Vec::new();

            for response in call.responses.iter().skip(1).take(sent) {
                match embedded(Some(response)) {
                    Ok(found) => vectors.extend(found),
                    // What earlier rounds stored is kept, and the next run redoes this batch.
                    Err(error) if no_key(&error) => {
                        return status("Save an Embedding API key in the Vault Chat settings before indexing")
                    }
                    Err(error) => return status(&format!("Indexing stopped: {error}")),
                }
            }

            let mut vectors = vectors.into_iter();
            let writes = state["pending"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|note| {
                    let heads = note["heads"].as_array().map_or(0, Vec::len);
                    let stored: Vec<Value> = note["heads"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .zip(vectors.by_ref().take(heads))
                        .map(|(heading, vector)| json!([heading, vector]))
                        .collect();

                    json!({
                        "type": "storeSet",
                        "key": key(note["path"].as_str().unwrap_or("")),
                        "value": json!({ "h": note["h"], "t": note["t"], "m": model(call), "p": stored }).to_string()
                    })
                })
                .collect();

            advance(call, &list(call), state["after"].as_str().unwrap_or(""), &state["known"], writes)
        }
        Some("pause") => status(&format!(
            "Indexed {done} of {} notes. Run Index Vault again to continue.",
            state["total"]
        )),
        _ => status(&format!("Vault QA index is up to date: {done} notes")),
    }
}

// ---- searching it

/// What a question asks for besides the keyword search: its own vector and every stored one.
pub(crate) fn search_requests(call: &Call) -> Vec<Value> {
    let mut requests = vec![embed_request(call, &[call.message.clone()])];

    requests.extend(shard_lists());
    requests
}

/// The stored passages nearest to the question, as `{ path, i, h }`, best first.
pub(crate) fn nearest(call: &Call, responses: &[Response], limit: usize) -> Result<Vec<Value>, String> {
    let question = embedded(responses.first())?;
    let question = unpack(question.first().ok_or("the embedding service sent no vector")?);
    let mut scored: Vec<(i32, Value)> = Vec::new();

    for entry in responses.iter().skip(1).flat_map(|response| response.value.as_array().into_iter().flatten()) {
        let note: Value = serde_json::from_str(entry["value"].as_str().unwrap_or("")).unwrap_or(Value::Null);

        if note["m"] != model(call) {
            continue;
        }

        let path = entry["key"].as_str().and_then(|key| key.get(4..)).unwrap_or("");

        for (index, passage) in note["p"].as_array().into_iter().flatten().enumerate() {
            let score = similarity(&unpack(passage[1].as_str().unwrap_or("")), &question);

            scored.push((score, json!({ "path": path, "i": index, "h": note["h"] })));
        }
    }

    if scored.is_empty() {
        return Err("the vault is not indexed. Run Index Vault from the command palette".into());
    }

    scored.sort_by(|left, right| right.0.cmp(&left.0));
    Ok(scored.into_iter().take(limit).map(|(_, hit)| hit).collect())
}

/// The text of each hit, from notes read after the search. A note edited since
/// it was indexed is left out, because its passages may have moved.
pub(crate) fn hit_passages(hits: &[Value], notes: &[Response]) -> Vec<Value> {
    let read: HashMap<&str, &str> = notes
        .iter()
        .filter(|response| response.ok)
        .filter_map(|response| Some((response.value["path"].as_str()?, response.value["markdown"].as_str()?)))
        .collect();

    hits.iter()
        .filter_map(|hit| {
            let path = hit["path"].as_str()?;
            let markdown = read.get(path)?;

            if hit["h"] != hash(markdown).as_str() {
                return None;
            }

            let (heading, text) = passages(markdown).into_iter().nth(hit["i"].as_u64()? as usize)?;

            Some(json!({ "path": path, "heading": heading, "text": text }))
        })
        .collect()
}
