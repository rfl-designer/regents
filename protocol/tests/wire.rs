use regents_protocol::channel::{
    Autonomy, DaemonMessage, Decision, Hello, KeptReason, Platform, RejectReason, ServerMessage,
};
use regents_protocol::inventory::CliInventory;
use regents_protocol::pairing::{PairingStarted, StartPairing, TokenPoll, TokenStatus};
use regents_protocol::run::{ApprovalAction, FinishResult, Part, PlanState, RunEvent, ToolState};
use regents_protocol::{PROTOCOL_VERSION, Version};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn roundtrip<T: Serialize + DeserializeOwned>(example: Value) {
    let parsed: T = serde_json::from_value(example.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), example);
}

fn parse<T: DeserializeOwned>(example: Value) -> T {
    serde_json::from_value(example).unwrap()
}

#[test]
fn pairing_messages_roundtrip() {
    roundtrip::<StartPairing>(json!({ "hostname": "mac-do-rafa", "platform": "macos", "daemon_version": "0.1.0" }));
    roundtrip::<PairingStarted>(json!({
        "device_code": "d".repeat(43),
        "user_code": "ABCD-2345",
        "approval_url": "https://regents.test/device/approve?code=ABCD-2345",
        "interval": 5,
        "expires_in": 600,
    }));
    roundtrip::<TokenPoll>(json!({ "device_code": "d".repeat(43) }));
    roundtrip::<TokenStatus>(json!({ "status": "pending" }));
    roundtrip::<TokenStatus>(json!({
        "status": "approved",
        "token": "t".repeat(43),
        "approved_by": "Rafael",
        "device": { "id": 7, "name": "mac-do-rafa" },
    }));
    roundtrip::<TokenStatus>(json!({ "status": "expired" }));
}

#[test]
fn server_messages_roundtrip() {
    roundtrip::<ServerMessage>(json!({
        "type": "welcome",
        "device": { "id": 7, "name": "mac-do-rafa" },
        "runs": [{ "run_id": 3, "last_sequence": 12 }],
    }));
    roundtrip::<ServerMessage>(json!({ "type": "incompatible", "expected": "2.0" }));
    roundtrip::<ServerMessage>(json!({ "type": "worktree.remove", "task_id": 12, "generation": 2 }));
    roundtrip::<ServerMessage>(json!({
        "type": "run.start",
        "run_id": 3,
        "cli": "claude",
        "model": null,
        "root": "/Users/rafa/code/app",
        "native_session_id": "abc-123",
        "task_id": 12,
        "session_root": "/Users/rafa/code/app",
        "input": "oi",
        "autonomy": "supervised",
        "device_mcp": [],
        "env": {},
        "attachments": [],
    }));
    roundtrip::<ServerMessage>(json!({
        "type": "run.start",
        "run_id": 3,
        "cli": "claude",
        "model": null,
        "root": "/Users/rafa/code/app",
        "native_session_id": "abc-123",
        "input": "@dev corrija o teste",
        "autonomy": "edits_allowed",
        "device_mcp": ["figma"],
        "env": { "GITHUB_TOKEN": "x" },
        "attachments": [{ "id": 9, "name": "erro.png", "size": 2048, "content_type": "image/png" }],
    }));
    roundtrip::<ServerMessage>(json!({
        "type": "run.start",
        "run_id": 4,
        "cli": "claude",
        "model": "opus",
        "root": "/Users/rafa/code/app",
        "native_session_id": null,
        "input": "oi",
        "autonomy": "supervised",
        "device_mcp": [],
        "env": {},
        "attachments": [],
    }));
    roundtrip::<DaemonMessage>(json!({ "type": "attachment.request", "run_id": 3, "attachment_id": 9 }));
    roundtrip::<ServerMessage>(json!({
        "type": "attachment.chunk", "run_id": 3, "attachment_id": 9, "index": 0, "last": true, "data": "aGk=",
    }));
    roundtrip::<ServerMessage>(json!({ "type": "attachment.failed", "run_id": 3, "attachment_id": 9 }));
    roundtrip::<DaemonMessage>(json!({
        "type": "attachment.upload", "run_id": 3, "upload_id": 2, "name": "saida.txt", "index": 0, "last": true,
        "data": "aGk=",
    }));
    roundtrip::<ServerMessage>(json!({
        "type": "attachment.stored", "run_id": 3, "upload_id": 2, "attachment_id": 11,
    }));
    roundtrip::<ServerMessage>(json!({
        "type": "attachment.upload_failed", "run_id": 3, "upload_id": 2, "reason": "too big",
    }));
    roundtrip::<ServerMessage>(json!({
        "type": "mcp.response", "run_id": 3, "request_id": 1, "result": { "tools": [] },
    }));
    roundtrip::<DaemonMessage>(json!({
        "type": "mcp.request", "run_id": 3, "request_id": 1, "method": "tools/list", "params": null,
    }));
    roundtrip::<ServerMessage>(json!({ "type": "run.stop", "run_id": 3 }));
    roundtrip::<ServerMessage>(json!({ "type": "inventory.refresh" }));
    roundtrip::<ServerMessage>(json!({ "type": "ack", "run_id": 3, "sequence": 12 }));
    roundtrip::<ServerMessage>(json!({
        "type": "approval.decided",
        "run_id": 3,
        "key": "toolu_1",
        "decision": "approve_once",
        "message": null,
    }));
    roundtrip::<ServerMessage>(json!({
        "type": "approval.decided",
        "run_id": 3,
        "key": "toolu_2",
        "decision": "reject",
        "message": "não mexa nisso",
    }));
    roundtrip::<ServerMessage>(json!({ "type": "revoked" }));
    roundtrip::<ServerMessage>(json!({ "type": "ping" }));
}

#[test]
fn daemon_messages_roundtrip() {
    roundtrip::<DaemonMessage>(json!({
        "type": "hello",
        "protocol": "2.0",
        "daemon_version": "0.1.0",
        "platform": "linux",
        "roots": ["/home/rafa/code"],
        "inventory": {
            "claude": { "installed": true, "version": "2.1.0", "logged_in": true },
            "codex": { "installed": true, "version": "0.172.0", "logged_in": true },
            "agy": { "installed": true, "version": "1.5.19", "logged_in": false },
            "mcp_servers": ["github"],
        },
        "runs": [{ "run_id": 3, "last_sequence": 12 }],
        "approvals": [{ "run_id": 3, "key": "toolu_1" }],
    }));
    roundtrip::<DaemonMessage>(json!({
        "type": "hello",
        "protocol": "2.0",
        "daemon_version": "0.1.0",
        "platform": "macos",
        "roots": [],
        "inventory": { "claude": { "installed": false, "version": null, "logged_in": false }, "codex": { "installed": false, "version": null, "logged_in": false }, "agy": { "installed": false, "version": null, "logged_in": false } },
        "runs": [],
        "approvals": [],
    }));
    roundtrip::<DaemonMessage>(json!({
        "type": "run.event",
        "run_id": 3,
        "sequence": 1,
        "event": { "kind": "started", "native_session_id": "abc-123" },
    }));
    roundtrip::<DaemonMessage>(json!({ "type": "run.rejected", "run_id": 3, "reason": "root_busy" }));
    roundtrip::<DaemonMessage>(json!({
        "type": "run.rejected",
        "run_id": 3,
        "reason": "worktree_failed",
        "detail": "fatal: a branch já está em uso",
    }));
    roundtrip::<DaemonMessage>(json!({
        "type": "worktree.removal",
        "task_id": 12,
        "generation": 2,
        "kept": [
            { "repository": "app", "reason": "dirty" },
            { "repository": "api", "reason": "unpushed" },
            { "repository": "web", "reason": "busy" },
            { "repository": "docs", "reason": "unchecked" },
        ],
    }));
    roundtrip::<DaemonMessage>(json!({ "type": "worktree.removal", "task_id": 12, "generation": 1, "kept": [] }));
    roundtrip::<DaemonMessage>(json!({
        "type": "inventory",
        "inventory": { "claude": { "installed": true, "version": "2.1.0", "logged_in": false }, "codex": { "installed": false, "version": null, "logged_in": false }, "agy": { "installed": false, "version": null, "logged_in": false } },
    }));
    roundtrip::<DaemonMessage>(json!({ "type": "pong" }));
}

#[test]
fn run_events_roundtrip() {
    roundtrip::<RunEvent>(json!({ "kind": "started", "native_session_id": "abc-123" }));
    roundtrip::<RunEvent>(json!({ "kind": "part.opened", "index": 0, "part": { "type": "text", "text": "" } }));
    roundtrip::<RunEvent>(json!({ "kind": "part.opened", "index": 1, "part": { "type": "reasoning", "text": "" } }));
    roundtrip::<RunEvent>(json!({
        "kind": "part.opened",
        "index": 2,
        "part": { "type": "tool", "name": "Bash", "input": { "command": "ls" }, "state": "running", "output": null },
    }));
    roundtrip::<RunEvent>(json!({ "kind": "part.delta", "index": 0, "text": "Olá" }));
    roundtrip::<RunEvent>(json!({
        "kind": "part.closed",
        "index": 2,
        "part": { "type": "tool", "name": "Bash", "input": { "command": "ls" }, "state": "completed", "output": "a.rs" },
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "part.closed",
        "index": 3,
        "part": { "type": "plan", "items": [{ "text": "ler", "state": "in_progress" }] },
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "plan.updated",
        "index": 3,
        "items": [{ "text": "ler", "state": "completed" }, { "text": "editar", "state": "pending" }],
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "usage.updated",
        "tokens": { "input": 10, "cache_write": 20, "cache_read": 30, "output": 40 },
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "finished",
        "result": "completed",
        "exit_code": 0,
        "error": null,
        "tokens": { "input": 10, "cache_write": 20, "cache_read": 30, "output": 40 },
        "stderr": null,
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "finished",
        "result": "failed",
        "exit_code": null,
        "error": "falhou",
        "tokens": { "input": 0, "cache_write": 0, "cache_read": 0, "output": 0 },
        "stderr": "linha 1\nfalhou feio\n",
    }));
}

#[test]
fn a_finished_from_a_daemon_that_predates_the_stderr_field_has_none() {
    let event: RunEvent = parse(json!({
        "kind": "finished",
        "result": "failed",
        "exit_code": 1,
        "error": "falhou",
        "tokens": { "input": 0, "cache_write": 0, "cache_read": 0, "output": 0 },
    }));

    let RunEvent::Finished { stderr, .. } = event else {
        panic!("esperava finished")
    };
    assert_eq!(stderr, None);
}

#[test]
fn tokens_use_64_bit_counters() {
    let event: RunEvent = parse(json!({
        "kind": "finished",
        "result": "completed",
        "exit_code": 0,
        "error": null,
        "tokens": { "input": 5_000_000_000u64, "cache_write": 0, "cache_read": 0, "output": 0 },
    }));

    let RunEvent::Finished { tokens, .. } = event else {
        panic!("esperava finished")
    };
    assert_eq!(tokens.input, 5_000_000_000);
}

#[test]
fn a_message_with_an_extra_field_still_deserializes() {
    let message: ServerMessage = parse(json!({ "type": "ack", "run_id": 3, "sequence": 12, "novo": true }));
    assert_eq!(
        message,
        ServerMessage::Ack {
            run_id: 3,
            sequence: 12
        }
    );

    let message: DaemonMessage =
        parse(json!({ "type": "run.rejected", "run_id": 3, "reason": "root_busy", "novo": 1 }));
    assert_eq!(
        message,
        DaemonMessage::RunRejected {
            run_id: 3,
            reason: RejectReason::RootBusy,
            detail: None
        }
    );

    let event: RunEvent = parse(json!({ "kind": "part.delta", "index": 0, "text": "a", "novo": [] }));
    assert_eq!(
        event,
        RunEvent::PartDelta {
            index: 0,
            text: "a".into()
        }
    );
}

#[test]
fn an_unknown_type_becomes_unknown() {
    assert_eq!(
        parse::<ServerMessage>(json!({ "type": "futuro", "x": 1 })),
        ServerMessage::Unknown
    );
    assert_eq!(
        parse::<DaemonMessage>(json!({ "type": "futuro" })),
        DaemonMessage::Unknown
    );
    assert_eq!(
        parse::<RunEvent>(json!({ "kind": "futuro", "x": 1 })),
        RunEvent::Unknown
    );
}

#[test]
fn a_new_part_type_becomes_unknown_inside_a_run_event() {
    let event: RunEvent = parse(json!({ "kind": "part.opened", "index": 4, "part": { "type": "image", "url": "x" } }));
    assert_eq!(
        event,
        RunEvent::PartOpened {
            index: 4,
            part: Part::Unknown
        }
    );
}

#[test]
fn a_new_tool_state_becomes_unknown() {
    let part: Part =
        parse(json!({ "type": "tool", "name": "Bash", "input": null, "state": "cancelled", "output": null }));
    assert_eq!(
        part,
        Part::Tool {
            name: "Bash".into(),
            input: Value::Null,
            state: ToolState::Unknown,
            output: None
        }
    );
}

#[test]
fn a_new_plan_state_becomes_unknown() {
    let part: Part = parse(json!({ "type": "plan", "items": [{ "text": "a", "state": "blocked" }] }));
    let Part::Plan { items } = part else {
        panic!("esperava plan")
    };
    assert_eq!(items[0].state, PlanState::Unknown);
}

#[test]
fn a_new_finish_result_becomes_unknown() {
    let event: RunEvent = parse(json!({
        "kind": "finished",
        "result": "timeout",
        "exit_code": null,
        "error": null,
        "tokens": { "input": 0, "cache_write": 0, "cache_read": 0, "output": 0 },
    }));
    let RunEvent::Finished { result, .. } = event else {
        panic!("esperava finished")
    };
    assert_eq!(result, FinishResult::Unknown);
}

#[test]
fn a_new_reject_reason_becomes_unknown() {
    let message: DaemonMessage = parse(json!({ "type": "run.rejected", "run_id": 3, "reason": "sem_disco" }));
    assert_eq!(
        message,
        DaemonMessage::RunRejected {
            run_id: 3,
            reason: RejectReason::Unknown,
            detail: None
        }
    );
}

#[test]
fn session_lost_is_a_reject_reason() {
    let message: DaemonMessage = parse(json!({ "type": "run.rejected", "run_id": 3, "reason": "session_lost" }));
    assert_eq!(
        message,
        DaemonMessage::RunRejected {
            run_id: 3,
            reason: RejectReason::SessionLost,
            detail: None
        }
    );
    assert_eq!(
        serde_json::to_value(RejectReason::SessionLost).unwrap(),
        json!("session_lost")
    );
}

#[test]
fn a_new_platform_becomes_unknown() {
    let start: StartPairing = parse(json!({ "hostname": "h", "platform": "windows", "daemon_version": "0.1.0" }));
    assert_eq!(start.platform, Platform::Unknown);
}

#[test]
fn an_unknown_part_serializes_as_unknown() {
    assert_eq!(
        serde_json::to_value(Part::Unknown).unwrap(),
        json!({ "type": "unknown" })
    );
}

#[test]
fn a_message_missing_a_required_field_fails() {
    assert!(serde_json::from_value::<ServerMessage>(json!({ "type": "ack", "run_id": 3 })).is_err());
}

#[test]
fn version_parses_and_displays() {
    let version = Version::parse("1.3").unwrap();
    assert_eq!(version, Version { major: 1, minor: 3 });
    assert_eq!(version.to_string(), "1.3");
    assert_eq!(PROTOCOL_VERSION.to_string(), "2.6");
}

#[test]
fn version_rejects_malformed_text() {
    for text in ["", "1", "1.", ".1", "1.0.0", "a.b", "1.-2", "70000.0"] {
        assert!(Version::parse(text).is_err(), "aceitou `{text}`");
    }
}

#[test]
fn version_compatibility_follows_the_major() {
    assert!(Version::parse("2.5").unwrap().is_compatible_with(&PROTOCOL_VERSION));
    assert!(PROTOCOL_VERSION.is_compatible_with(&Version::parse("2.5").unwrap()));
    assert!(!Version::parse("1.0").unwrap().is_compatible_with(&PROTOCOL_VERSION));
    assert!(!Version::parse("3.0").unwrap().is_compatible_with(&PROTOCOL_VERSION));
}

#[test]
fn version_serializes_as_text() {
    assert_eq!(
        serde_json::to_value(Version { major: 1, minor: 3 }).unwrap(),
        json!("1.3")
    );
    assert_eq!(
        serde_json::from_value::<Version>(json!("2.1")).unwrap(),
        Version { major: 2, minor: 1 }
    );
    assert!(serde_json::from_value::<Version>(json!("x")).is_err());
}

#[test]
fn approval_requests_roundtrip() {
    roundtrip::<RunEvent>(json!({
        "kind": "approval.requested",
        "key": "toolu_1",
        "part": 2,
        "action": { "kind": "command", "command": "cargo test" },
        "reason": "o comando escreve fora da raiz",
        "session_rules": ["Bash(cargo test:*)"],
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "approval.requested",
        "key": "toolu_2",
        "part": null,
        "action": { "kind": "edit", "path": "/work/a.rs", "diff": "@@ -1 +1 @@\n-a\n+b\n", "input": null },
        "reason": null,
        "session_rules": [],
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "approval.requested",
        "key": "toolu_3",
        "part": 0,
        "action": { "kind": "edit", "path": "/work/n.ipynb", "diff": null, "input": { "cell": 1 } },
        "reason": null,
        "session_rules": [],
    }));
    roundtrip::<RunEvent>(json!({
        "kind": "approval.requested",
        "key": "toolu_4",
        "part": 1,
        "action": { "kind": "tool", "name": "WebFetch", "input": { "url": "https://example.com" } },
        "reason": null,
        "session_rules": ["WebFetch"],
    }));
}

#[test]
fn unknown_values_in_the_approval_enums_do_not_break_parsing() {
    assert_eq!(parse::<Autonomy>(json!("paranoid")), Autonomy::Unknown);
    assert_eq!(parse::<Decision>(json!("defer")), Decision::Unknown);
    assert_eq!(
        parse::<ApprovalAction>(json!({ "kind": "mcp", "server": "x" })),
        ApprovalAction::Unknown
    );
}

#[test]
fn a_hello_without_approvals_parses_with_an_empty_list() {
    let hello: Hello = parse(json!({
        "protocol": "2.0",
        "daemon_version": "0.1.0",
        "platform": "macos",
        "roots": [],
        "inventory": { "claude": { "installed": false, "version": null, "logged_in": false } },
        "runs": [],
    }));
    assert!(hello.approvals.is_empty());
    assert_eq!(hello.inventory.codex, CliInventory::default());
    assert_eq!(hello.inventory.cli("agy"), Some(&CliInventory::default()));
    assert_eq!(hello.inventory.cli("gemini"), None);
}

#[test]
fn the_debug_of_the_secrets_shows_only_the_names() {
    let secrets = regents_protocol::channel::Secrets([("GITHUB_TOKEN".to_owned(), "ghp_x".to_owned())].into());
    assert_eq!(format!("{secrets:?}"), r#"{"GITHUB_TOKEN"}"#);
}

#[test]
fn only_a_credential_name_reaches_the_environment_of_a_run() {
    use regents_protocol::channel::is_secret_name;

    for name in [
        "NPM_TOKEN",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "GITHUB_PAT",
        "PGPASSWORD",
        "DATABASE_URL",
    ] {
        assert!(is_secret_name(name), "{name}");
    }
    for name in [
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "PATH",
        "HTTPS_PROXY",
        "https_proxy",
        "NODE_OPTIONS",
        "XDG_CONFIG_HOME",
        "NPM_CONFIG_SCRIPT_SHELL",
        "PIP_INDEX_URL",
        "RUSTC_WRAPPER",
        "EDITOR",
    ] {
        assert!(!is_secret_name(name), "{name}");
    }
}

#[test]
fn a_run_start_without_attachments_parses_with_an_empty_list() {
    let message: ServerMessage = parse(json!({
        "type": "run.start", "run_id": 1, "cli": "claude", "model": null, "root": "/r",
        "native_session_id": null, "input": "oi", "autonomy": "supervised",
    }));
    let ServerMessage::RunStart { attachments, .. } = message else {
        panic!("expected run.start");
    };
    assert!(attachments.is_empty());
}

#[test]
fn a_run_start_of_protocol_2_5_still_parses() {
    let message: ServerMessage = parse(json!({
        "type": "run.start", "run_id": 1, "cli": "claude", "model": null, "root": "/r",
        "native_session_id": null, "input": "oi", "autonomy": "supervised",
    }));
    let ServerMessage::RunStart {
        task_id, session_root, ..
    } = message
    else {
        panic!("expected run.start");
    };
    assert_eq!((task_id, session_root), (None, None));
}

#[test]
fn the_workdir_event_roundtrips_and_stale_base_defaults_to_false() {
    roundtrip::<RunEvent>(json!({ "kind": "workdir", "root": "/h/worktrees/12/app", "stale_base": true }));
    let event: RunEvent = parse(json!({ "kind": "workdir", "root": "/h/worktrees/12/app" }));
    assert_eq!(
        event,
        RunEvent::Workdir {
            root: "/h/worktrees/12/app".into(),
            stale_base: false
        }
    );
}

#[test]
fn the_nested_kept_reason_goes_on_the_wire_by_its_name() {
    roundtrip::<DaemonMessage>(json!({
        "type": "worktree.removal", "task_id": 1, "generation": 1,
        "kept": [{ "repository": "app", "reason": "nested" }],
    }));
}

#[test]
fn a_new_kept_reason_becomes_unknown() {
    let message: DaemonMessage = parse(json!({
        "type": "worktree.removal", "task_id": 1, "generation": 1,
        "kept": [{ "repository": "app", "reason": "locked" }],
    }));
    let DaemonMessage::WorktreeRemoval { kept, .. } = message else {
        panic!("expected worktree.removal");
    };
    assert_eq!(kept[0].reason, KeptReason::Unknown);
}
