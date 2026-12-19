#![allow(unsafe_code)]
//! WIT-exported Marbles task provider.
//!
//! This is the same records-backed Marbles engine as `mb`, exposed as a Loam
//! provider Spore. The exported interface is `marbles:tasks/tasks@0.1.0`; every
//! method receives the MCP tool arguments as a JSON string and returns the
//! result JSON string. Loam and loam-mcp discover this WIT export from the
//! installed component; there is no parallel MCP manifest.

wit_bindgen::generate!({
    path: "spores/marbles/wit-provider",
    world: "provider",
});

use std::collections::BTreeMap;

use marbles::adapter::Adapter;
use marbles::records_cli;
use marbles::records_exec;
use marbles::store;

use exports::marbles::tasks::tasks::Guest;
use serde_json::{json, Value};

struct Component;

fn arg_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn first_str(args: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| arg_str(args, key))
}

fn arg_bool(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn arg_i64(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

fn actor(args: &Value) -> String {
    first_str(args, &["actor", "assignee"]).unwrap_or_else(|| "agent".into())
}

fn run_cli(argv: &[String], args: &Value) -> Result<Value, String> {
    let mut env = BTreeMap::new();
    env.insert("MARBLES_ACTOR".to_string(), actor(args));
    if let Some(project) = arg_str(args, "project") {
        env.insert("MARBLES_PROJECT".to_string(), project);
    }
    let invocation = records_cli::parse(argv, &env)?;
    let store = Adapter::open("marbles".into()).map_err(|error| error.to_string())?;
    let now = store::now();
    records_exec::execute(&store, &invocation, now)
}

fn b64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::new();
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk.len() > 2 && chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk.len() > 3 && chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

fn decode_offset(cursor: Option<String>) -> i64 {
    let Some(cursor) = cursor else { return 0 };
    let Some(bytes) = b64_decode(&cursor) else { return 0 };
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value.get("offset").and_then(Value::as_i64))
        .unwrap_or(0)
        .max(0)
}

fn encode_offset(offset: i64) -> String {
    b64_encode(format!("{{\"offset\":{offset}}}").as_bytes())
}


fn task_principal() -> String {
    std::env::var("TASK_PRINCIPAL").unwrap_or_else(|_| "avery@fpl.dev".into())
}

fn allowed_projects() -> Option<Vec<String>> {
    let raw = std::env::var("TASK_PROJECTS").ok()?;
    let raw = raw.trim();
    if raw.is_empty() || raw == "*" {
        return None;
    }
    Some(
        raw.split(',')
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .collect(),
    )
}

fn project_allowed(project: &str) -> bool {
    match allowed_projects() {
        Some(allowed) => allowed.iter().any(|item| item == project),
        None => true,
    }
}

fn scope_json() -> Value {
    json!({
        "principal": task_principal(),
        "authorized_task_projects": match allowed_projects() {
            Some(allowed) => Value::Array(allowed.into_iter().map(Value::String).collect()),
            None => json!(["*"]),
        },
        "desktop": "fpl"
    })
}

fn lower(text: &str) -> String {
    text.to_ascii_lowercase()
}

fn task_matches(task: &Value, args: &Value, all: bool, ready: bool, blocked: bool) -> bool {
    let status = task.get("status").and_then(Value::as_str).unwrap_or("");
    let project = task.get("project").and_then(Value::as_str).unwrap_or("");
    if !project_allowed(project) {
        return false;
    }
    if let Some(wanted) = arg_str(args, "project")
        && project != wanted
    {
        return false;
    }
    if let Some(id) = arg_str(args, "task_id")
        && task.get("id").and_then(Value::as_str) != Some(id.as_str())
    {
        return false;
    }
    if !all && status == "closed" && arg_str(args, "status").as_deref() != Some("closed") {
        return false;
    }
    if let Some(wanted) = arg_str(args, "status")
        && status != wanted
    {
        return false;
    }
    let issue_type = task.get("issue_type").and_then(Value::as_str).unwrap_or("");
    if let Some(wanted) = first_str(args, &["issue_type", "type"])
        && issue_type != wanted
    {
        return false;
    }
    if let Some(wanted) = arg_str(args, "assignee")
        && task.get("assignee").and_then(Value::as_str).unwrap_or("") != wanted
    {
        return false;
    }
    if let Some(wanted) = arg_str(args, "label")
        && !task
            .get("labels")
            .and_then(Value::as_array)
            .map(|labels| labels.iter().any(|label| label.as_str() == Some(wanted.as_str())))
            .unwrap_or(false)
    {
        return false;
    }
    if let Some(query) = arg_str(args, "query") {
        let haystack = format!(
            "{} {} {} {}",
            task.get("id").and_then(Value::as_str).unwrap_or(""),
            task.get("title").and_then(Value::as_str).unwrap_or(""),
            task.get("description").and_then(Value::as_str).unwrap_or(""),
            task.get("labels")
                .and_then(Value::as_array)
                .map(|labels| labels.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                .unwrap_or_default()
        );
        if !lower(&haystack).contains(&lower(&query)) {
            return false;
        }
    }
    let deps = task.get("dependency_count").and_then(Value::as_i64).unwrap_or(0);
    if blocked && status != "blocked" && deps == 0 {
        return false;
    }
    if ready {
        let now = store::now();
        let available = task.get("available_at").and_then(Value::as_i64).unwrap_or(0);
        let assignee = task.get("assignee").and_then(Value::as_str).unwrap_or("");
        let expires = task.get("expires_at").and_then(Value::as_i64).unwrap_or(0);
        let claimable = assignee.is_empty() || (expires > 0 && expires <= now);
        if !(status == "open" && deps == 0 && available <= now && claimable) {
            return false;
        }
    }
    true
}

fn list(args: &Value) -> Result<Value, String> {
    let all = arg_bool(args, "all") || arg_str(args, "status").as_deref() == Some("closed");
    let ready = arg_bool(args, "ready");
    let blocked = arg_bool(args, "blocked");
    let limit = arg_i64(args, "limit").unwrap_or(20).clamp(1, 50);
    let offset = decode_offset(arg_str(args, "cursor"));
    if let Some(project) = arg_str(args, "project")
        && !project_allowed(&project)
    {
        return Err("task project is outside the authorized scope".into());
    }
    let mut argv = vec!["list".to_string(), "--all".into(), "--limit".into(), "5000".into()];
    if let Some(project) = arg_str(args, "project") {
        argv.insert(0, project);
        argv.insert(0, "--project".into());
    }
    let raw = run_cli(&argv, args)?;
    let rows = raw.as_array().cloned().unwrap_or_default();
    let raw_total = rows.len() as i64;
    let matched: Vec<Value> = rows
        .into_iter()
        .filter(|task| task_matches(task, args, all, ready, blocked))
        .collect();
    let total = matched.len() as i64;
    let start = offset.min(total) as usize;
    let end = (offset + limit).min(total) as usize;
    let page = matched[start..end].to_vec();
    let has_more = total > offset + limit;
    Ok(json!({
        "provider": "marbles",
        "lineage": lineage(),
        "other_lineage": {"kind": "native", "binary": "marbles"},
        "scope": scope_json(),
        "query": {
            "ready": ready,
            "blocked": blocked,
            "project": arg_str(args, "project"),
            "status": arg_str(args, "status"),
            "issue_type": first_str(args, &["issue_type", "type"]),
            "assignee": arg_str(args, "assignee"),
            "label": arg_str(args, "label"),
            "text": arg_str(args, "query"),
            "all": all
        },
        "source": "mb list --all",
        "tasks": page,
        "total_fetched": raw_total,
        "total_matched": total,
        "total_known": raw_total < 5000,
        "truncated": has_more || raw_total >= 5000,
        "complete": raw_total < 5000 && offset + limit >= total,
        "continuation_required": raw_total >= 5000 && !has_more,
        "cursor": {"offset": offset, "limit": limit},
        "next_cursor": if has_more { Some(encode_offset(offset + limit)) } else { None }
    }))
}

fn get(args: &Value) -> Result<Value, String> {
    let id = first_str(args, &["task_id", "id"]).ok_or("task_id is required")?;
    let rows = run_cli(&[ "show".into(), id.clone() ], args)?;
    let task = rows
        .as_array()
        .and_then(|rows| rows.first())
        .cloned()
        .unwrap_or(rows);
    if let Some(project) = task.get("project").and_then(Value::as_str)
        && !project_allowed(project)
    {
        return Err("task is outside the authorized scope".into());
    }
    let revision = json!({
        "id": id,
        "revision": task.get("updated_at").cloned().unwrap_or(json!(store::now())),
        "origin": lineage().get("book").cloned().unwrap_or(Value::Null)
    });
    Ok(json!({
        "provider": "marbles",
        "lineage": lineage(),
        "task": task,
        "revision": revision,
        "audit": {"read_only": true}
    }))
}

fn objective(args: &Value) -> Result<Value, String> {
    let id = first_str(args, &["goal_id", "objective_id", "task_id"]).ok_or("goal_id is required")?;
    let objective = run_cli(&["goal".into(), "show".into(), id], args)?;
    Ok(json!({
        "provider": "marbles",
        "lineage": lineage(),
        "scope": scope_json(),
        "objective": objective,
        "note": "goal/epic/task hierarchy is project-local; cross-project blockers are dependency edges."
    }))
}

fn lineage() -> Value {
    let env = |key: &str| std::env::var(key).ok().filter(|value| !value.is_empty());
    json!({
        "kind": "records",
        "binary": "mb",
        "book": env("RECORDS_BOOK").unwrap_or_else(|| "fpl/avery/marbles".into()),
        "records_root": env("RECORDS_ROOT"),
        "collection": env("RECORDS_COLLECTION").unwrap_or_else(|| "marbles".into()),
        "policy_path": env("MYCELIUM_MB_POLICY"),
        "desktop": env("MARBLES_DESKTOP")
    })
}

fn stats(args: &Value) -> Result<Value, String> {
    let mut raw = run_cli(&["stats".into()], args)?;
    let allowed = allowed_projects();
    if let (Some(allowed), Some(map)) = (&allowed, raw.as_object_mut()) {
        map.retain(|project, _| allowed.iter().any(|item| item == project));
    }
    let mut projects = 0u64;
    let mut total = 0u64;
    let mut by_status = serde_json::Map::new();
    if let Some(map) = raw.as_object() {
        for (_, entry) in map {
            projects += 1;
            total += entry.get("total").and_then(Value::as_u64).unwrap_or(0);
            if let Some(statuses) = entry.get("by_status").and_then(Value::as_object) {
                for (status, count) in statuses {
                    let value = count.as_u64().unwrap_or(0);
                    let current = by_status
                        .get(status)
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    by_status.insert(status.clone(), json!(current + value));
                }
            }
        }
    }
    let stats = json!({
        "projects": projects,
        "total": total,
        "by_status": by_status,
        "by_project": raw
    });
    let backlog = if allowed.is_none() {
        run_cli(&["portfolio".into()], args).ok().map(|value| {
            json!({
                "days": value.get("days").cloned().unwrap_or(Value::Null),
                "stale_days": value.get("stale_days").cloned().unwrap_or(Value::Null),
                "totals": value.get("totals").cloned().unwrap_or(Value::Null),
            })
        })
    } else {
        None
    };
    Ok(json!({
        "provider": "marbles",
        "lineage": lineage(),
        "scope": scope_json(),
        "stats": stats,
        "backlog": backlog,
        "backlog_scope": if backlog.is_some() { "all-projects" } else { "omitted-for-scoped-principal" },
        "note": "stats.total covers every record in the authorized project scope; backlog.totals comes from mb portfolio and excludes goal records by mb semantics"
    }))
}

fn manifest() -> Value {
    let manifest: Value = serde_json::from_str(include_str!("mb-manifest.json"))
        .unwrap_or_else(|_| json!({"version": env!("CARGO_PKG_VERSION"), "operations": []}));
    let _ = records_cli::COMMANDS;
    json!({
        "provider": "marbles",
        "lineage": lineage(),
        "manifest": manifest,
        "cache": {
            "max_age_seconds": 0,
            "invalidate_on": "binary/version change; tools/list is not mutated by this call"
        }
    })
}

fn create(args: &Value) -> Result<Value, String> {
    let title = arg_str(args, "title").ok_or("title is required")?;
    let project = arg_str(args, "project").ok_or("project is required")?;
    if !project_allowed(&project) {
        return Err("task project is outside the authorized scope".into());
    }
    let mut argv = vec!["--project".into(), project.clone(), "create".into(), title.clone()];
    if let Some(description) = arg_str(args, "description") {
        argv.extend(["--description".into(), description]);
    }
    if let Some(priority) = arg_i64(args, "priority") {
        argv.extend(["--priority".into(), priority.to_string()]);
    }
    if let Some(issue_type) = first_str(args, &["issue_type", "type"]) {
        argv.extend(["--type".into(), issue_type]);
    }
    if let Some(labels) = args.get("labels") {
        let text = match labels {
            Value::String(text) => text.clone(),
            Value::Array(items) => items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(","),
            _ => String::new(),
        };
        if !text.is_empty() {
            argv.extend(["--labels".into(), text]);
        }
    }
    if let Some(parent) = arg_str(args, "parent") {
        argv.extend(["--parent".into(), parent]);
    }
    if let Some(task_id) = first_str(args, &["task_id", "id"]) {
        argv.extend(["--id".into(), task_id]);
    }
    if let Some(available_at) = arg_i64(args, "available_at") {
        argv.extend(["--available-at".into(), available_at.to_string()]);
    }
    if let Some(external_ref) = arg_str(args, "external_ref") {
        argv.extend(["--external-ref".into(), external_ref]);
    }
    if let Some(metadata) = args.get("metadata").filter(|value| !value.is_null()) {
        argv.extend(["--metadata".into(), metadata.to_string()]);
    }
    if arg_bool(args, "dry_run") {
        return Ok(json!({"dry_run": true, "action": "create", "project": project, "title": title}));
    }
    let answer = run_cli(&argv, args)?;
    Ok(json!({"provider": "marbles", "created": answer}))
}

fn update(args: &Value) -> Result<Value, String> {
    let id = first_str(args, &["task_id", "id"]).ok_or("task_id is required")?;
    if allowed_projects().is_some() {
        let existing = get(args)?;
        if let Some(project) = existing.get("task").and_then(|task| task.get("project")).and_then(Value::as_str)
            && !project_allowed(project)
        {
            return Err("task is outside the authorized scope".into());
        }
    }
    let mut argv = vec!["update".into(), id.clone()];
    if let Some(title) = arg_str(args, "title") {
        argv.extend(["--title".into(), title]);
    }
    if let Some(description) = arg_str(args, "description") {
        argv.extend(["--description".into(), description]);
    }
    if let Some(status) = arg_str(args, "status") {
        argv.extend(["--status".into(), status]);
    }
    if let Some(priority) = arg_i64(args, "priority") {
        argv.extend(["--priority".into(), priority.to_string()]);
    }
    if let Some(notes) = arg_str(args, "append_notes") {
        argv.extend(["--append-notes".into(), notes]);
    }
    if let Some(metadata) = args.get("metadata").filter(|value| !value.is_null()) {
        argv.extend(["--metadata".into(), metadata.to_string()]);
    }
    if arg_bool(args, "dry_run") {
        return Ok(json!({"dry_run": true, "action": "update", "task_id": id, "argv": argv}));
    }
    let answer = run_cli(&argv, args)?;
    Ok(json!({"provider": "marbles", "task": answer}))
}

fn dependency(args: &Value) -> Result<Value, String> {
    let action = arg_str(args, "action").unwrap_or_else(|| "add".into());
    let child = arg_str(args, "child").ok_or("child is required")?;
    let parent = arg_str(args, "parent").ok_or("parent is required")?;
    if arg_bool(args, "dry_run") {
        return Ok(json!({"dry_run": true, "action": "dependency", "dependency_action": action, "child": child, "parent": parent}));
    }
    let verb = if action == "remove" || action == "rm" { "rm" } else { "add" };
    let answer = run_cli(&["dep".into(), verb.into(), child, parent], args)?;
    Ok(json!({"provider": "marbles", "dependency": answer}))
}

fn claim(args: &Value) -> Result<Value, String> {
    let id = first_str(args, &["task_id", "id"]).ok_or("task_id is required")?;
    let action = arg_str(args, "action").unwrap_or_else(|| "claim".into());
    if arg_bool(args, "dry_run") {
        return Ok(json!({"dry_run": true, "action": "claim", "claim_action": action, "task_id": id}));
    }
    let mut argv = vec![action.clone(), id];
    if action == "claim" {
        if let Some(assignee) = arg_str(args, "assignee") {
            argv.extend(["--as".into(), assignee]);
        }
        if arg_bool(args, "human") {
            argv.push("--human".into());
        }
        if let Some(ttl) = arg_i64(args, "ttl_seconds") {
            argv.extend(["--ttl".into(), ttl.to_string()]);
        }
    } else if let Some(assignee) = arg_str(args, "assignee") {
        argv.extend(["--as".into(), assignee]);
    }
    let answer = run_cli(&argv, args)?;
    Ok(json!({"provider": "marbles", "claim": answer}))
}

fn close(args: &Value) -> Result<Value, String> {
    let id = first_str(args, &["task_id", "id"]).ok_or("task_id is required")?;
    if !arg_bool(args, "confirm") {
        return Err("close requires confirm=true".into());
    }
    let approval = args.get("approval").cloned().unwrap_or(Value::Null);
    if approval.get("reason").and_then(Value::as_str).unwrap_or("").is_empty()
        || approval.get("approver").and_then(Value::as_str).unwrap_or("").is_empty()
    {
        return Err("close requires approval with reason and approver".into());
    }
    let mut argv = vec!["close".into(), id];
    if let Some(pr) = arg_str(args, "pr") {
        argv.extend(["--pr".into(), pr]);
    }
    if let Some(commit) = arg_str(args, "commit") {
        argv.extend(["--commit".into(), commit]);
    }
    if let Some(ack) = arg_str(args, "ack") {
        argv.extend(["--ack".into(), ack]);
    }
    if let Some(reason) = arg_str(args, "reason") {
        argv.extend(["--reason".into(), reason]);
    }
    let answer = run_cli(&argv, args)?;
    Ok(json!({"provider": "marbles", "task": answer}))
}

fn move_task(args: &Value) -> Result<Value, String> {
    let id = first_str(args, &["task_id", "id"]).ok_or("task_id is required")?;
    if arg_bool(args, "dry_run") {
        return Ok(json!({"dry_run": true, "action": "move", "task_id": id}));
    }
    let current_project = arg_str(args, "project");
    let target_project = first_str(args, &["to_project"]).or(current_project.clone());
    if let (Some(from), Some(to)) = (current_project.as_deref(), target_project.as_deref())
        && from != to
    {
        return Err("cross-project move is not exposed by the records Spore yet".into());
    }
    let parent_changed = arg_bool(args, "clear_parent")
        || args.get("to_parent").is_some()
        || args.get("parent").is_some();
    if parent_changed {
        let parent = first_str(args, &["to_parent", "parent"]);
        let mut argv = vec!["update".into(), id.clone()];
        if let Some(parent) = parent {
            let metadata = json!({"parent": parent}).to_string();
            argv.extend(["--metadata".into(), metadata]);
        } else {
            let metadata = json!({"parent": null}).to_string();
            argv.extend(["--metadata".into(), metadata]);
        }
        let answer = run_cli(&argv, args)?;
        return Ok(json!({"provider": "marbles", "moved": answer}));
    }
    let task = get(args)?;
    Ok(json!({"provider": "marbles", "moved": task.get("task").cloned().unwrap_or(Value::Null)}))
}

fn operation(args: &Value, op: &Value) -> Result<Value, String> {
    let action = first_str(op, &["action", "kind", "operation", "op", "type"])
        .unwrap_or_else(|| "create".into());
    let mut merged = args.clone();
    let map = op.as_object().cloned().unwrap_or_default();
    if let Value::Object(base) = &mut merged {
        for (key, value) in map {
            if key != "action" && key != "kind" && key != "operation" && key != "op" {
                base.insert(key, value);
            }
        }
    }
    match action.as_str() {
        "create" => create(&merged),
        "update" => update(&merged),
        "dependency" | "dep" => dependency(&merged),
        "claim" | "touch" | "release" => {
            let mut m = merged;
            if let Value::Object(base) = &mut m {
                base.insert("action".into(), json!(action));
            }
            claim(&m)
        }
        "close" => close(&merged),
        "move" => move_task(&merged),
        other => Err(format!("unsupported bulk operation {other}")),
    }
}

fn propose(args: &Value) -> Result<Value, String> {
    let operations = args
        .get("operations")
        .or_else(|| args.get("operation").map(|_| args))
        .map(|value| match value {
            Value::Array(items) => items.clone(),
            other => vec![other.clone()],
        })
        .unwrap_or_default();
    if operations.is_empty() {
        return Err("operations must contain at least one operation".into());
    }
    let mut dry = args.clone();
    if let Value::Object(base) = &mut dry {
        base.insert("dry_run".into(), json!(true));
    }
    let mut proposals = Vec::new();
    for op in &operations {
        proposals.push(operation(&dry, op)?);
    }
    Ok(json!({
        "provider": "marbles",
        "status": "proposed",
        "dry_run": true,
        "count": proposals.len(),
        "proposals": proposals
    }))
}

fn bulk(args: &Value) -> Result<Value, String> {
    let operations = args
        .get("operations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if operations.is_empty() {
        return Err("operations must contain at least one operation".into());
    }
    if arg_bool(args, "dry_run") {
        let proposals: Vec<Value> = operations
            .iter()
            .map(|op| {
                let mut dry = args.clone();
                if let Value::Object(base) = &mut dry {
                    base.insert("dry_run".into(), json!(true));
                }
                operation(&dry, op).unwrap_or_else(|error| json!({"error": error, "operation": op}))
            })
            .collect();
        return Ok(json!({"provider": "marbles", "dry_run": true, "proposals": proposals}));
    }
    let mut results = Vec::new();
    for op in operations {
        results.push(operation(args, &op)?);
    }
    Ok(json!({"provider": "marbles", "results": results}))
}

fn execute(name: &str, request: String) -> Result<String, String> {
    let args: Value = if request.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&request).map_err(|error| format!("invalid request JSON: {error}"))?
    };
    let value = match name {
        "list" => list(&args)?,
        "get" => get(&args)?,
        "objective" => objective(&args)?,
        "stats" => stats(&args)?,
        "manifest" => manifest(),
        "create" => create(&args)?,
        "update" => update(&args)?,
        "dependency" => dependency(&args)?,
        "claim" => claim(&args)?,
        "bulk" => bulk(&args)?,
        "propose" => propose(&args)?,
        "close" => close(&args)?,
        "move" => move_task(&args)?,
        other => return Err(format!("unknown tasks method {other}")),
    };
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

impl Guest for Component {
    fn tasks_list(request: String) -> Result<String, String> {
        execute("list", request)
    }
    fn tasks_get(request: String) -> Result<String, String> {
        execute("get", request)
    }
    fn tasks_objective(request: String) -> Result<String, String> {
        execute("objective", request)
    }
    fn tasks_create(request: String) -> Result<String, String> {
        execute("create", request)
    }
    fn tasks_update(request: String) -> Result<String, String> {
        execute("update", request)
    }
    fn tasks_dependency(request: String) -> Result<String, String> {
        execute("dependency", request)
    }
    fn tasks_claim(request: String) -> Result<String, String> {
        execute("claim", request)
    }
    fn tasks_propose(request: String) -> Result<String, String> {
        execute("propose", request)
    }
    fn tasks_bulk(request: String) -> Result<String, String> {
        execute("bulk", request)
    }
    fn tasks_close(request: String) -> Result<String, String> {
        execute("close", request)
    }
    fn tasks_manifest(request: String) -> Result<String, String> {
        execute("manifest", request)
    }
    fn tasks_stats(request: String) -> Result<String, String> {
        execute("stats", request)
    }
    fn tasks_move(request: String) -> Result<String, String> {
        execute("move", request)
    }
}
export!(Component);

fn main() {}
