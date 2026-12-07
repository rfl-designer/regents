use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_regents-device"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn version_shows_daemon_and_protocol_versions() {
    let output = run(&["--version"]);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("regents-device {} (protocolo 2.0)\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_argument_prints_usage_and_exits_with_2() {
    let output = run(&["foo"]);

    assert_eq!(output.status.code(), Some(2));
    let usage = String::from_utf8(output.stderr).unwrap();
    for command in [
        "pair <url>",
        "run",
        "unpair",
        "status",
        "roots add <pasta>",
        "roots remove <pasta>",
        "roots list",
    ] {
        assert!(usage.contains(command), "uso sem `{command}`: {usage}");
    }
}

#[test]
fn no_argument_prints_usage_and_exits_with_2() {
    assert_eq!(run(&[]).status.code(), Some(2));
}
