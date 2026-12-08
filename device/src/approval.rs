use crate::claude::{OUTPUT_LIMIT, cut_output};
use regents_protocol::channel::Decision;
use regents_protocol::run::{ApprovalAction, ApprovalAsk};
use serde_json::{Value, json};
use similar::TextDiff;

const REJECTED: &str = "rejected";

pub fn ask(request: &Value, part: Option<u32>) -> ApprovalAsk {
    let body = &request["request"];
    let name = body["tool_name"].as_str().unwrap_or_default();
    ApprovalAsk {
        key: request["request_id"].as_str().unwrap_or_default().to_owned(),
        part,
        action: action(name, &body["input"]),
        reason: ["decision_reason", "description"]
            .iter()
            .find_map(|field| body[field].as_str().filter(|text| !text.is_empty()))
            .map(str::to_owned),
        session_rules: session_rules(body).iter().map(rule_text).collect(),
    }
}

pub fn reply(request: &Value, decision: Decision, message: Option<&str>) -> String {
    let body = &request["request"];
    let response = match decision {
        Decision::ApproveOnce => json!({ "behavior": "allow", "updatedInput": body["input"] }),
        Decision::ApproveRun => json!({
            "behavior": "allow",
            "updatedInput": body["input"],
            "updatedPermissions": [{
                "type": "addRules",
                "rules": session_rules(body),
                "behavior": "allow",
                "destination": "session",
            }],
        }),
        Decision::Reject | Decision::Unknown => {
            json!({ "behavior": "deny", "message": message.unwrap_or(REJECTED) })
        }
    };
    json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": request["request_id"], "response": response },
    })
    .to_string()
}

fn action(name: &str, input: &Value) -> ApprovalAction {
    let text = |field: &str| input[field].as_str().unwrap_or_default().to_owned();
    match name {
        "Bash" => ApprovalAction::Command {
            command: cut_output(&text("command")),
        },
        "Write" | "Edit" | "MultiEdit" => ApprovalAction::Edit {
            path: text("file_path"),
            diff: Some(cut_output(&diff(name, input))),
            input: None,
        },
        "NotebookEdit" => ApprovalAction::Edit {
            path: text("notebook_path"),
            diff: None,
            input: Some(capped(input)),
        },
        _ => ApprovalAction::Tool {
            name: name.to_owned(),
            input: capped(input),
        },
    }
}

pub(crate) fn capped(input: &Value) -> Value {
    let json = input.to_string();
    if json.len() > OUTPUT_LIMIT {
        Value::String(cut_output(&json))
    } else {
        input.clone()
    }
}

fn diff(name: &str, input: &Value) -> String {
    let path = input["file_path"].as_str().unwrap_or_default();
    let old = if std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
        std::fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    let new = match name {
        "Write" => input["content"].as_str().unwrap_or_default().to_owned(),
        "Edit" => substitute(&old, input),
        _ => input["edits"]
            .as_array()
            .into_iter()
            .flatten()
            .fold(old.clone(), |text, edit| substitute(&text, edit)),
    };
    TextDiff::from_lines(&old, &new)
        .unified_diff()
        .context_radius(3)
        .header(path, path)
        .to_string()
}

fn substitute(text: &str, edit: &Value) -> String {
    let from = edit["old_string"].as_str().unwrap_or_default();
    let to = edit["new_string"].as_str().unwrap_or_default();
    match (from.is_empty(), edit["replace_all"] == true) {
        (true, _) if text.is_empty() => to.to_owned(),
        (true, _) => text.to_owned(),
        (false, true) => text.replace(from, to),
        (false, false) => text.replacen(from, to, 1),
    }
}

/// Só as regras `allow` da própria ferramenta: o `claude` também sugere `setMode`,
/// `addDirectories` e regras de outras ferramentas, e o daemon não as repassa.
fn session_rules(body: &Value) -> Vec<Value> {
    let name = &body["tool_name"];
    body["permission_suggestions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|suggestion| suggestion["type"] == "addRules" && suggestion["behavior"] == "allow")
        .filter_map(|suggestion| suggestion["rules"].as_array())
        .filter(|rules| rules.iter().all(|rule| rule["toolName"] == *name))
        .flatten()
        .cloned()
        .collect()
}

fn rule_text(rule: &Value) -> String {
    let name = rule["toolName"].as_str().unwrap_or_default();
    match rule["ruleContent"].as_str() {
        Some(content) => format!("{name}({content})"),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ask, reply};
    use regents_protocol::channel::Decision;
    use regents_protocol::run::ApprovalAction;
    use serde_json::{Value, json};

    fn request(tool: &str, input: Value, suggestions: Value) -> Value {
        json!({
            "type": "control_request", "request_id": "r-1",
            "request": { "subtype": "can_use_tool", "tool_name": tool, "input": input, "permission_suggestions": suggestions },
        })
    }

    fn rule(tool: &str, content: Option<&str>) -> Value {
        json!({ "toolName": tool, "ruleContent": content })
    }

    fn allow(rules: Vec<Value>, destination: &str) -> Value {
        json!({ "type": "addRules", "rules": rules, "behavior": "allow", "destination": destination })
    }

    #[test]
    fn the_session_scope_keeps_only_allow_rules_of_the_same_tool() {
        let suggestions = json!([
            allow(vec![rule("Bash", Some("ls")), rule("Bash", None)], "localSettings"),
            allow(vec![rule("Read", Some("//tmp/**"))], "session"),
            allow(vec![rule("Bash", Some("ls")), rule("Read", None)], "session"),
            { "type": "addRules", "rules": [rule("Bash", Some("rm"))], "behavior": "deny", "destination": "session" },
            { "type": "setMode", "mode": "acceptEdits", "destination": "session" },
            { "type": "addDirectories", "directories": ["/tmp"], "destination": "session" },
        ]);
        let asked = ask(&request("Bash", json!({ "command": "ls" }), suggestions), None);
        assert_eq!(asked.session_rules, ["Bash(ls)", "Bash"]);

        let none = ask(
            &request("Bash", json!({}), json!([{ "type": "setMode", "mode": "plan" }])),
            None,
        );
        assert!(none.session_rules.is_empty());
    }

    #[test]
    fn the_reason_prefers_the_decision_reason_and_skips_empty_text() {
        let mut body = request("Read", json!({}), json!([]));
        body["request"]["description"] = json!("lê o arquivo");
        assert_eq!(ask(&body, None).reason.as_deref(), Some("lê o arquivo"));
        body["request"]["decision_reason"] = json!("fora da raiz");
        assert_eq!(ask(&body, None).reason.as_deref(), Some("fora da raiz"));
        body["request"]["decision_reason"] = json!("");
        body["request"]["description"] = json!("");
        assert_eq!(ask(&body, None).reason, None);
    }

    #[test]
    fn a_tool_without_its_own_shape_keeps_name_and_input_and_a_huge_input_becomes_cut_text() {
        let small = ask(
            &request("WebFetch", json!({ "url": "https://a.test" }), json!([])),
            Some(3),
        );
        assert_eq!(small.part, Some(3));
        assert_eq!(
            small.action,
            ApprovalAction::Tool {
                name: "WebFetch".into(),
                input: json!({ "url": "https://a.test" })
            }
        );

        let huge = ask(
            &request("Agent", json!({ "prompt": "x".repeat(100_000) }), json!([])),
            None,
        );
        let ApprovalAction::Tool {
            input: Value::String(text),
            ..
        } = huge.action
        else {
            panic!("o input grande vira texto");
        };
        assert!(text.contains("bytes cortados") && text.len() < 70_000);
    }

    #[test]
    fn a_notebook_edit_keeps_the_input_and_has_no_diff() {
        let input = json!({ "notebook_path": "/tmp/a.ipynb", "new_source": "1" });
        let asked = ask(&request("NotebookEdit", input.clone(), json!([])), None);
        assert_eq!(
            asked.action,
            ApprovalAction::Edit {
                path: "/tmp/a.ipynb".into(),
                diff: None,
                input: Some(input)
            }
        );
    }

    fn diff_of(tool: &str, input: Value) -> String {
        match ask(&request(tool, input, json!([])), None).action {
            ApprovalAction::Edit { diff: Some(diff), .. } => diff,
            other => panic!("esperava `edit` com diff, veio {other:?}"),
        }
    }

    #[test]
    fn edit_replaces_the_first_match_or_all_of_them_and_multi_edit_applies_in_order() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "a\nb\na\n").unwrap();
        let path = file.path().to_str().unwrap();

        let first = diff_of(
            "Edit",
            json!({ "file_path": path, "old_string": "a", "new_string": "X" }),
        );
        assert_eq!(
            first,
            format!("--- {path}\n+++ {path}\n@@ -1,3 +1,3 @@\n-a\n+X\n b\n a\n")
        );
        let all = diff_of(
            "Edit",
            json!({ "file_path": path, "old_string": "a", "new_string": "X", "replace_all": true }),
        );
        assert_eq!(
            all,
            format!("--- {path}\n+++ {path}\n@@ -1,3 +1,3 @@\n-a\n+X\n b\n-a\n+X\n")
        );
        let multi = diff_of(
            "MultiEdit",
            json!({ "file_path": path, "edits": [
                { "old_string": "b", "new_string": "c" },
                { "old_string": "c", "new_string": "d" },
            ] }),
        );
        assert_eq!(
            multi,
            format!("--- {path}\n+++ {path}\n@@ -1,3 +1,3 @@\n a\n-b\n+d\n a\n")
        );
    }

    #[test]
    fn write_of_a_missing_file_is_all_additions_and_a_diff_over_64_kb_is_cut() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("novo.txt");
        let path = path.to_str().unwrap();
        let small = diff_of("Write", json!({ "file_path": path, "content": "a\nb\n" }));
        assert_eq!(small, format!("--- {path}\n+++ {path}\n@@ -0,0 +1,2 @@\n+a\n+b\n"));

        let big = diff_of(
            "Write",
            json!({ "file_path": path, "content": "linha\n".repeat(20_000) }),
        );
        assert!(big.contains("bytes cortados") && big.len() < 70_000);
    }

    #[test]
    fn replies_allow_with_the_original_input_and_deny_with_the_message() {
        let input = json!({ "command": "ls" });
        let suggestions = json!([allow(vec![rule("Bash", Some("ls"))], "localSettings")]);
        let request = request("Bash", input.clone(), suggestions);
        let parse = |decision, message| -> Value { serde_json::from_str(&reply(&request, decision, message)).unwrap() };

        let once = parse(Decision::ApproveOnce, None);
        assert_eq!(once["response"]["request_id"], "r-1");
        assert_eq!(
            once["response"]["response"],
            json!({ "behavior": "allow", "updatedInput": input })
        );
        let run = parse(Decision::ApproveRun, None);
        assert_eq!(
            run["response"]["response"]["updatedPermissions"],
            json!([allow(vec![rule("Bash", Some("ls"))], "session")])
        );
        assert_eq!(
            parse(Decision::Reject, Some("não"))["response"]["response"],
            json!({ "behavior": "deny", "message": "não" })
        );
        assert_eq!(
            parse(Decision::Unknown, None)["response"]["response"],
            json!({ "behavior": "deny", "message": "rejected" })
        );
    }
}
