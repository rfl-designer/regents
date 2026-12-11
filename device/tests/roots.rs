use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use std::process::{Command, Output};
use tempfile::TempDir;

fn device(home: &TempDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_regents-device"))
        .args(args)
        .env("REGENTS_DEVICE_HOME", home.path())
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn saved_roots(home: &TempDir) -> Value {
    let config: Value = serde_json::from_slice(&std::fs::read(home.path().join("config.json")).unwrap()).unwrap();
    config["roots"].clone()
}

fn real(path: &std::path::Path) -> String {
    std::fs::canonicalize(path).unwrap().to_str().unwrap().to_owned()
}

#[test]
fn add_saves_the_realpath_of_a_symlink_and_asks_for_restart() {
    let home = TempDir::new().unwrap();
    let area = TempDir::new().unwrap();
    let target = area.path().join("projeto");
    std::fs::create_dir(&target).unwrap();
    let link = area.path().join("atalho");
    symlink(&target, &link).unwrap();

    let output = device(&home, &["roots", "add", link.to_str().unwrap()]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(saved_roots(&home), json!([real(&target)]));
    assert!(stdout(&output).contains("Rode `regents-device service` para o servidor ver a lista nova."));
}

#[test]
fn add_refuses_a_missing_folder_and_a_file() {
    let home = TempDir::new().unwrap();
    let area = TempDir::new().unwrap();
    let file = area.path().join("arquivo.txt");
    std::fs::write(&file, "x").unwrap();

    for path in [area.path().join("nao-existe"), file] {
        let output = device(&home, &["roots", "add", path.to_str().unwrap()]);

        assert_eq!(output.status.code(), Some(1));
        assert!(
            stderr(&output).contains("não é uma pasta que existe"),
            "{}",
            stderr(&output)
        );
    }
    assert!(!home.path().join("config.json").exists());
}

#[test]
fn add_refuses_the_whole_disk_the_home_and_what_is_above_it() {
    let home = TempDir::new().unwrap();
    let user_home = TempDir::new().unwrap();
    let projects = user_home.path().join("projetos");
    std::fs::create_dir(&projects).unwrap();
    let add = |path: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_regents-device"))
            .args(["roots", "add", path.to_str().unwrap()])
            .env("REGENTS_DEVICE_HOME", home.path())
            .env("HOME", user_home.path())
            .output()
            .unwrap()
    };

    for path in [
        std::path::Path::new("/"),
        user_home.path(),
        user_home.path().parent().unwrap(),
    ] {
        let output = add(path);

        assert_eq!(output.status.code(), Some(1), "{}", path.display());
        assert!(stderr(&output).contains("aberta demais"), "{}", stderr(&output));
    }
    assert_eq!(add(&projects).status.code(), Some(0));
    assert_eq!(saved_roots(&home), json!([real(&projects)]));
}

#[test]
fn add_does_not_repeat_a_folder_reached_by_two_paths() {
    let home = TempDir::new().unwrap();
    let area = TempDir::new().unwrap();
    let target = area.path().join("projeto");
    std::fs::create_dir(&target).unwrap();
    let link = area.path().join("atalho");
    symlink(&target, &link).unwrap();

    device(&home, &["roots", "add", target.to_str().unwrap()]);
    let output = device(&home, &["roots", "add", link.to_str().unwrap()]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(saved_roots(&home), json!([real(&target)]));
}

#[test]
fn list_prints_one_root_per_line_and_says_when_empty() {
    let home = TempDir::new().unwrap();
    assert!(stdout(&device(&home, &["roots", "list"])).contains("Nenhuma pasta liberada."));
    let (first, second) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    device(&home, &["roots", "add", first.path().to_str().unwrap()]);
    device(&home, &["roots", "add", second.path().to_str().unwrap()]);

    let output = device(&home, &["roots", "list"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        format!("{}\n{}\n", real(first.path()), real(second.path()))
    );
}

#[test]
fn remove_matches_by_realpath_and_asks_for_restart() {
    let home = TempDir::new().unwrap();
    let area = TempDir::new().unwrap();
    let target = area.path().join("projeto");
    std::fs::create_dir(&target).unwrap();
    let link = area.path().join("atalho");
    symlink(&target, &link).unwrap();
    device(&home, &["roots", "add", target.to_str().unwrap()]);

    let output = device(&home, &["roots", "remove", link.to_str().unwrap()]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(saved_roots(&home), json!([]));
    assert!(stdout(&output).contains("Rode `regents-device service`"));
}

#[test]
fn remove_matches_by_text_when_the_folder_no_longer_exists() {
    let home = TempDir::new().unwrap();
    let area = TempDir::new().unwrap();
    let target = area.path().join("apagada");
    std::fs::create_dir(&target).unwrap();
    device(&home, &["roots", "add", target.to_str().unwrap()]);
    let saved = real(&target);
    std::fs::remove_dir(&target).unwrap();

    let output = device(&home, &["roots", "remove", &saved]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(saved_roots(&home), json!([]));
}

#[test]
fn remove_refuses_a_folder_that_is_not_in_the_list() {
    let home = TempDir::new().unwrap();
    let folder = TempDir::new().unwrap();

    let output = device(&home, &["roots", "remove", folder.path().to_str().unwrap()]);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("não está na lista"), "{}", stderr(&output));
}

#[test]
fn roots_without_a_known_subcommand_exits_2() {
    let home = TempDir::new().unwrap();

    assert_eq!(device(&home, &["roots"]).status.code(), Some(2));
    assert_eq!(device(&home, &["roots", "add"]).status.code(), Some(2));
}
