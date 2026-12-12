//! Todo comando git do daemon: o `TaskWorktree` de uma `Task` por repositório (Spec #165).

use crate::config::Paths;
use regents_protocol::channel::{KeptReason, KeptWorktree};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const FETCH_LIMIT: Duration = Duration::from_secs(60);
const DETAIL_LIMIT: usize = 200;

pub struct Repository {
    pub top: PathBuf,
    pub common_dir: PathBuf,
    pub name: String,
}

type Key = (i64, PathBuf);

/// Uma linha de `worktrees.json`: o caminho de uma chave, que não muda mais.
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    task_id: i64,
    common_dir: PathBuf,
    path: PathBuf,
    repository: String,
}

impl Entry {
    fn key(&self) -> Key {
        (self.task_id, self.common_dir.clone())
    }

    /// O nome da pasta do worktree: dois repositórios de mesmo nome na Task se distinguem pelo sufixo (`app-2`).
    fn label(&self) -> String {
        self.path
            .file_name()
            .map_or_else(|| self.repository.clone(), |name| name.to_string_lossy().into_owned())
    }
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    /// O caminho já dado a uma chave que ainda não criou o `TaskWorktree`.
    reserved: HashMap<Key, PathBuf>,
    locks: HashMap<Key, Arc<tokio::sync::Mutex<()>>>,
}

#[derive(Clone)]
pub struct Worktrees {
    folder: PathBuf,
    list: PathBuf,
    state: Arc<Mutex<State>>,
}

/// `Ok(None)`: a raiz não é um repositório com `origin` e roda como está. `Err`: o git não soube responder.
pub fn repository_of(root: &Path) -> Result<Option<Repository>, String> {
    // Sem `.git` acima da raiz o git nem é chamado: uma máquina sem git segue rodando as raízes que não são repositório.
    if !root.ancestors().any(|dir| dir.join(".git").exists()) {
        return Ok(None);
    }
    let paths = git_now(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
        ],
    );
    let paths = match paths {
        Ok(paths) => paths,
        Err(detail) if detail.contains("not a git repository") => return Ok(None),
        Err(detail) => return Err(detail),
    };
    match git_now(root, &["remote", "get-url", "origin"]) {
        Err(detail) if detail.contains("No such remote") => return Ok(None),
        Err(detail) => return Err(detail),
        Ok(_) => {}
    }
    let mut lines = paths.lines();
    let top = lines.next().and_then(|line| std::fs::canonicalize(line).ok());
    let common_dir = lines.next().and_then(|line| std::fs::canonicalize(line).ok());
    let (Some(top), Some(common_dir)) = (top, common_dir) else {
        return Ok(None);
    };
    let Some(name) = top.file_name().map(|name| name.to_string_lossy().into_owned()) else {
        return Ok(None);
    };
    Ok(Some(Repository { top, common_dir, name }))
}

impl Worktrees {
    pub fn load(paths: &Paths) -> Self {
        let folder = paths.home().join("worktrees");
        let folder = match std::fs::create_dir_all(&folder).and_then(|()| std::fs::canonicalize(&folder)) {
            Ok(canonical) => canonical,
            Err(error) => {
                tracing::warn!("não criei a pasta dos TaskWorktrees: {error}");
                folder
            }
        };
        let list = paths.home().join("worktrees.json");
        let entries = match std::fs::read(&list) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                // O arquivo ruim sai do caminho: o próximo `save` não pode apagar a única lista dos worktrees.
                let aside = list.with_extension("json.bad");
                tracing::error!("não li o worktrees.json, guardei em {}: {error}", aside.display());
                let _ = std::fs::rename(&list, aside);
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        let state = State {
            entries,
            ..State::default()
        };
        Self {
            folder,
            list,
            state: Arc::new(Mutex::new(state)),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// O caminho da chave: o da lista, ou um novo `<pasta>/<task_id>/<repositório>` que fica reservado.
    pub fn place(&self, task_id: i64, repo: &Repository) -> PathBuf {
        let key = (task_id, repo.common_dir.clone());
        let mut state = self.state();
        if let Some(entry) = state.entries.iter().find(|entry| entry.key() == key) {
            return entry.path.clone();
        }
        if let Some(path) = state.reserved.get(&key) {
            return path.clone();
        }
        let taken = |path: &PathBuf| {
            let others = state.entries.iter().map(|entry| &entry.path);
            others.chain(state.reserved.values()).any(|other| other == path)
        };
        let base = self.folder.join(task_id.to_string());
        let path = std::iter::once(base.join(&repo.name))
            .chain((2..).map(|n| base.join(format!("{}-{n}", repo.name))))
            .find(|path| !taken(path))
            .expect("a sequência de sufixos não acaba");
        state.reserved.insert(key, path.clone());
        path
    }

    /// Cria o `TaskWorktree` da chave se ele não existe. O `bool` é o `stale_base`.
    pub async fn ensure(&self, task_id: i64, repo: &Repository, path: &Path) -> Result<bool, String> {
        let key = (task_id, repo.common_dir.clone());
        let lock = self.lock(key);
        let _creating = lock.lock().await;
        if Self::is_worktree_of(repo, path).await {
            // Uma lista perdida ou um `save` que falhou deixou o worktree fora dela: sem o registro o `remove` não o vê.
            self.record(task_id, repo, path);
            return Ok(false);
        }
        // Uma pasta apagada à mão deixa o registro no git e o `add` recusaria a mesma pasta. Só o registro desta pasta
        // sai: um `worktree prune` limparia também os worktrees da pessoa que estão num volume fora do ar.
        if !path.exists() {
            let _ = git(&repo.top, &["worktree", "remove", &path.to_string_lossy()]).await;
        }
        let branch = branch_of(task_id);
        let stale_base = create(repo, path, &branch).await?;
        self.record(task_id, repo, path);
        Ok(stale_base)
    }

    /// A pasta é o topo de um work tree do repositório da chave, não uma pasta solta dentro de outro repositório.
    async fn is_worktree_of(repo: &Repository, path: &Path) -> bool {
        let args = [
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
        ];
        let Ok(paths) = git(path, &args).await else {
            return false;
        };
        let mut lines = paths.lines().map(std::fs::canonicalize);
        let (Some(Ok(top)), Some(Ok(common))) = (lines.next(), lines.next()) else {
            return false;
        };
        Some(top) == std::fs::canonicalize(path).ok() && common == repo.common_dir
    }

    /// Apaga os `TaskWorktrees` limpos da `Task`; devolve os que ficaram. A checagem e a remoção
    /// rodam sob a trava da chave, então um `run.start` da mesma chave espera e recria o `TaskWorktree`.
    pub async fn remove(&self, task_id: i64, in_use: impl Fn(&Path) -> bool) -> Vec<KeptWorktree> {
        let entries: Vec<Entry> = self
            .state()
            .entries
            .iter()
            .filter(|e| e.task_id == task_id)
            .cloned()
            .collect();
        let mut kept = Vec::new();
        for entry in entries {
            let reason = self.remove_if_clean(&entry, &in_use).await;
            if let Some(reason) = reason {
                kept.push(KeptWorktree {
                    repository: entry.label(),
                    reason,
                });
            }
        }
        kept
    }

    async fn remove_if_clean(&self, entry: &Entry, in_use: &impl Fn(&Path) -> bool) -> Option<KeptReason> {
        let lock = self.lock(entry.key());
        let _checking = lock.lock().await;
        if in_use(&entry.path) {
            return Some(KeptReason::Busy);
        }
        let reason = match entry.path.is_dir() {
            true => check(&entry.path, &branch_of(entry.task_id)).await,
            false => None,
        };
        match reason {
            Some(reason) => Some(reason),
            None => self.delete(entry).await,
        }
    }

    /// Tira o `TaskWorktree` do disco e da lista; o motivo, se o git recusou e nada saiu.
    async fn delete(&self, entry: &Entry) -> Option<KeptReason> {
        let common = entry.common_dir.as_path();
        // Sem pasta, o `remove` só limpa o registro dela: não há trabalho a perder.
        if !entry.path.is_dir() {
            let _ = git(common, &["worktree", "remove", &entry.path.to_string_lossy()]).await;
        }
        if entry.path.is_dir() {
            let path = entry.path.to_string_lossy();
            // Sem `--force`: o git recusa um worktree que ficou sujo depois da checagem e um que tem submódulo, que
            // levaria junto o repositório do submódulo.
            if let Err(refusal) = git(common, &["worktree", "remove", &path]).await {
                return Some(match refusal {
                    refusal if refusal.contains("submodule") => KeptReason::Nested,
                    refusal if refusal.contains("modified or untracked") => KeptReason::Dirty,
                    _ => KeptReason::Unchecked,
                });
            }
        }
        // A pasta da Task sai quando fica vazia; `remove_dir` recusa a que ainda guarda outro repositório.
        if let Some(task_folder) = entry.path.parent().filter(|parent| *parent != self.folder) {
            let _ = std::fs::remove_dir(task_folder);
        }
        let mut state = self.state();
        let key = entry.key();
        state.entries.retain(|other| other.key() != key);
        self.save(&state);
        None
    }

    fn lock(&self, key: Key) -> Arc<tokio::sync::Mutex<()>> {
        self.state().locks.entry(key).or_default().clone()
    }

    fn record(&self, task_id: i64, repo: &Repository, path: &Path) {
        let mut state = self.state();
        let key = (task_id, repo.common_dir.clone());
        state.reserved.remove(&key);
        if state.entries.iter().any(|entry| entry.key() == key) {
            return;
        }
        state.entries.push(Entry {
            task_id,
            common_dir: repo.common_dir.clone(),
            path: path.to_owned(),
            repository: repo.name.clone(),
        });
        self.save(&state);
    }

    fn save(&self, state: &State) {
        let saved = serde_json::to_vec_pretty(&state.entries)
            .map_err(std::io::Error::from)
            .and_then(|bytes| {
                let temporary = self.list.with_extension("json.tmp");
                std::fs::write(&temporary, bytes)?;
                std::fs::rename(&temporary, &self.list)
            });
        if let Err(error) = saved {
            tracing::warn!("não gravei o worktrees.json: {error}");
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn branch_of(task_id: i64) -> String {
    format!("regents/task-{task_id}")
}

/// A ordem da Spec 4.2, passo 6: a branch local, depois `origin/regents/task-<id>`, depois a branch padrão do origin.
/// O `bool` é o `stale_base`: o `fetch` falhou e a base é o último estado conhecido do origin.
async fn create(repo: &Repository, path: &Path, branch: &str) -> Result<bool, String> {
    let top = repo.top.as_path();
    let path = path.to_string_lossy();
    if git(
        top,
        &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")],
    )
    .await
    .is_ok()
    {
        return git(top, &["worktree", "add", "-q", &path, branch]).await.map(|_| false);
    }
    let stale_base = fetch(top).await.is_err();
    let pushed = format!("origin/{branch}");
    if git(
        top,
        &["show-ref", "--verify", "--quiet", &format!("refs/remotes/{pushed}")],
    )
    .await
    .is_ok()
    {
        return git(top, &["worktree", "add", "-q", "--track", "-b", branch, &path, &pushed])
            .await
            .map(|_| stale_base);
    }
    let default = default_branch(top).await?;
    git(
        top,
        &["worktree", "add", "-q", "--no-track", "-b", branch, &path, &default],
    )
    .await
    .map(|_| stale_base)
}

/// Sem `origin/HEAD` local, pergunta ao remoto e grava; sem resposta não há branch padrão conhecida.
async fn default_branch(top: &Path) -> Result<String, String> {
    let known = || git(top, &["symbolic-ref", "refs/remotes/origin/HEAD"]);
    if let Ok(default) = known().await {
        return Ok(default);
    }
    let asked = tokio::time::timeout(FETCH_LIMIT, git(top, &["remote", "set-head", "origin", "-a"])).await;
    let default = match asked {
        Ok(Ok(_)) => known().await,
        _ => Err(String::new()),
    };
    default.map_err(|_| {
        "não achei a branch padrão do origin: confira a rede e se o origin tem uma branch, depois rode `git remote set-head origin -a` no repositório".to_owned()
    })
}

/// `None`: limpo. Um erro de git nunca conta como saída vazia: na dúvida, `Unchecked`.
async fn check(path: &Path, branch: &str) -> Option<KeptReason> {
    let _ = fetch(path).await;
    match git(
        path,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )
    .await
    {
        Err(_) => return Some(KeptReason::Unchecked),
        Ok(changes) if !changes.is_empty() => return Some(KeptReason::Dirty),
        Ok(_) => {}
    }
    match git(path, &["ls-files", "-v"]).await {
        Err(_) => return Some(KeptReason::Unchecked),
        Ok(files) if files.lines().any(hidden_from_status) => return Some(KeptReason::Dirty),
        Ok(_) => {}
    }
    match holds_ignored_repository(path).await {
        Err(_) => return Some(KeptReason::Unchecked),
        Ok(true) => return Some(KeptReason::Nested),
        Ok(false) => {}
    }
    let has_branch = git(
        path,
        &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")],
    )
    .await
    .is_ok();
    // O reflog do `HEAD` morre com o worktree: um commit feito com `HEAD` solto e largado ali ficaria sem referência. Os
    // que um reflog de branch guarda (rebase, amend) sobrevivem na pasta comum, então só os soltos entram.
    let Ok(reflog) = git(path, &["reflog", "show", "--format=%H", "HEAD"]).await else {
        return Some(KeptReason::Unchecked);
    };
    let Ok(branches) = git(path, &["for-each-ref", "--format=%(refname)", "refs/heads"]).await else {
        return Some(KeptReason::Unchecked);
    };
    let mut kept_by_branches = BTreeSet::new();
    for branch_ref in branches.lines() {
        let Ok(log) = git(path, &["reflog", "show", "--format=%H", branch_ref]).await else {
            return Some(KeptReason::Unchecked);
        };
        kept_by_branches.extend(log.lines().map(str::to_owned));
    }
    let loose: BTreeSet<&str> = reflog.lines().filter(|sha| !kept_by_branches.contains(*sha)).collect();
    let mut args = vec!["rev-list", "HEAD"];
    if has_branch {
        args.push(branch);
    }
    args.extend(loose);
    args.extend(["--not", "--remotes=origin"]);
    match git(path, &args).await {
        Err(_) => Some(KeptReason::Unchecked),
        Ok(ahead) if !ahead.is_empty() => Some(KeptReason::Unpushed),
        Ok(_) => None,
    }
}

/// Um repositório dentro de uma pasta ignorada leva os commits dele junto com o worktree, e o `status` não o vê.
async fn holds_ignored_repository(path: &Path) -> Result<bool, String> {
    let ignored = git(
        path,
        &["ls-files", "--others", "--ignored", "--exclude-standard", "--directory"],
    )
    .await?;
    let top = path.to_owned();
    let found = tokio::task::spawn_blocking(move || {
        ignored
            .lines()
            .map(|line| top.join(line.trim_end_matches('/')))
            .any(|folder| has_git_inside(&folder, NESTED_DEPTH))
    })
    .await;

    Ok(found.unwrap_or(true))
}

const NESTED_DEPTH: usize = 4;

fn has_git_inside(folder: &Path, depth: usize) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let Ok(kind) = entry.file_type() else { return false };
        if entry.file_name() == ".git" {
            return true;
        }
        kind.is_dir() && depth > 0 && has_git_inside(&entry.path(), depth - 1)
    })
}

/// `--assume-unchanged` (letra minúscula) e `--skip-worktree` (`S`) escondem a mudança do `status`.
fn hidden_from_status(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(|tag| tag.is_ascii_lowercase() || tag == 'S')
}

/// Sem `--prune`: uma branch apagada no origin continua como `origin/*` local, que a remoção usa como prova de envio.
async fn fetch(top: &Path) -> Result<(), String> {
    let args = [
        "-c",
        "fetch.prune=false",
        "-c",
        "fetch.pruneTags=false",
        "fetch",
        "--no-prune",
        "origin",
    ];
    match tokio::time::timeout(FETCH_LIMIT, git(top, &args)).await {
        Ok(fetched) => fetched.map(drop),
        Err(_) => Err("fatal: o fetch passou de 60 s".to_owned()),
    }
}

fn command(dir: &Path, args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new("git");
    command
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "status.showUntrackedFiles=all",
            "-C",
        ])
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("LC_ALL", "C");
    command
}

fn outcome(output: &std::process::Output) -> Result<String, String> {
    match output.status.success() {
        true => Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned()),
        false => Err(detail(&String::from_utf8_lossy(&output.stderr))),
    }
}

fn git_now(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = command(dir, args).output().map_err(|error| error.to_string())?;
    outcome(&output)
}

async fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = tokio::process::Command::from(command(dir, args));
    let output = command
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|error| error.to_string())?;
    outcome(&output)
}

/// A primeira linha `fatal:` ou `error:` do `stderr` (senão a primeira não vazia).
fn detail(stderr: &str) -> String {
    let lines = || stderr.lines().map(str::trim).filter(|line| !line.is_empty());
    let line = lines()
        .find(|line| line.starts_with("fatal:") || line.starts_with("error:"))
        .or_else(|| lines().next())
        .unwrap_or("o git falhou sem mensagem");
    line.to_owned()
}

/// O corte vem depois da `Redaction`: um segredo cortado no limite sairia sem máscara.
pub fn clip(detail: &str) -> String {
    detail.chars().take(DETAIL_LIMIT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use tempfile::TempDir;

    /// Um origin local (`git init --bare`), um clone que faz de raiz do `Agent` e um clone que faz de outro `Device`.
    struct Fixture {
        dir: TempDir,
        paths: Paths,
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    impl Fixture {
        fn new() -> Self {
            let dir = TempDir::new().unwrap();
            let base = std::fs::canonicalize(dir.path()).unwrap();
            git(&base, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
            git(&base, &["clone", "-q", "origin.git", "seed"]);
            let seed = base.join("seed");
            std::fs::create_dir(seed.join("device")).unwrap();
            std::fs::write(seed.join("device/a.txt"), "a").unwrap();
            git(&seed, &["add", "-A"]);
            git(&seed, &["commit", "-qm", "c1"]);
            git(&seed, &["push", "-q", "origin", "main"]);
            git(&base, &["clone", "-q", "origin.git", "repo"]);
            let paths = Paths::at(base.join("home"));
            Self { dir, paths }
        }

        fn base(&self) -> PathBuf {
            std::fs::canonicalize(self.dir.path()).unwrap()
        }

        fn seed(&self) -> PathBuf {
            self.base().join("seed")
        }

        fn root(&self) -> PathBuf {
            self.base().join("repo")
        }

        fn repo(&self) -> Repository {
            repository_of(&self.root())
                .unwrap()
                .expect("a raiz é um repositório com origin")
        }

        /// Um commit novo no origin, pelo clone `seed`.
        fn push_file(&self, name: &str) {
            std::fs::write(self.seed().join(name), "x").unwrap();
            git(&self.seed(), &["add", "-A"]);
            git(&self.seed(), &["commit", "-qm", name]);
            git(&self.seed(), &["push", "-q", "origin", "HEAD"]);
        }

        async fn ensure(&self, worktrees: &Worktrees, task_id: i64) -> (PathBuf, Result<bool, String>) {
            let repo = self.repo();
            let path = worktrees.place(task_id, &repo);
            let made = worktrees.ensure(task_id, &repo, &path).await;
            (path, made)
        }
    }

    #[tokio::test]
    async fn a_new_worktree_starts_from_the_origin_default_branch_after_a_fetch() {
        let fixture = Fixture::new();
        fixture.push_file("depois.txt");
        let worktrees = Worktrees::load(&fixture.paths);

        let (path, made) = fixture.ensure(&worktrees, 7).await;

        assert_eq!(made, Ok(false));
        assert_eq!(path, worktrees.folder().join("7/repo"));
        assert!(path.join("depois.txt").is_file());
        assert_eq!(git(&path, &["branch", "--show-current"]), "regents/task-7");
        let upstream = Command::new("git")
            .arg("-C")
            .arg(&path)
            .args(["config", "branch.regents/task-7.merge"])
            .output()
            .unwrap();
        assert!(upstream.stdout.is_empty(), "a branch da Task não segue a main");
    }

    #[tokio::test]
    async fn a_worktree_folder_deleted_by_hand_is_recreated_on_the_same_branch_and_path() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, made) = fixture.ensure(&worktrees, 1).await;
        assert_eq!(made, Ok(false));
        std::fs::remove_dir_all(&path).unwrap();

        let (again, made) = fixture.ensure(&worktrees, 1).await;

        assert_eq!(made, Ok(false));
        assert_eq!(again, path);
        assert_eq!(git(&path, &["branch", "--show-current"]), "regents/task-1");
        assert!(path.join("device/a.txt").is_file());
    }

    #[tokio::test]
    async fn the_second_run_of_the_same_key_uses_the_same_path_and_does_not_fetch() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (first, made) = fixture.ensure(&worktrees, 1).await;
        assert_eq!(made, Ok(false));
        fixture.push_file("novo.txt");

        let (second, made) = fixture.ensure(&worktrees, 1).await;

        assert_eq!(made, Ok(false));
        assert_eq!(first, second);
        assert!(!second.join("novo.txt").exists());
    }

    #[tokio::test]
    async fn a_removed_worktree_comes_back_on_its_local_branch_with_no_fetch() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 3).await;
        std::fs::write(path.join("trabalho.txt"), "w").unwrap();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-qm", "w1"]);
        git(
            &fixture.root(),
            &["worktree", "remove", "--force", path.to_str().unwrap()],
        );
        fixture.push_file("novo.txt");

        let (again, made) = fixture.ensure(&worktrees, 3).await;

        assert_eq!(made, Ok(false));
        assert_eq!(again, path);
        assert!(again.join("trabalho.txt").is_file());
        assert!(!again.join("novo.txt").exists());
    }

    #[tokio::test]
    async fn a_task_branch_pushed_by_another_device_is_the_base_and_is_tracked() {
        let fixture = Fixture::new();
        git(&fixture.seed(), &["checkout", "-q", "-b", "regents/task-2"]);
        fixture.push_file("t2.txt");
        git(&fixture.seed(), &["checkout", "-q", "main"]);
        let worktrees = Worktrees::load(&fixture.paths);

        let (path, made) = fixture.ensure(&worktrees, 2).await;

        assert_eq!(made, Ok(false));
        assert!(path.join("t2.txt").is_file());
        assert_eq!(
            git(&path, &["config", "branch.regents/task-2.merge"]),
            "refs/heads/regents/task-2"
        );
    }

    #[tokio::test]
    async fn a_root_in_a_subfolder_maps_to_the_same_subfolder_of_the_worktree() {
        let fixture = Fixture::new();
        let repo = repository_of(&fixture.root().join("device")).unwrap().unwrap();
        assert_eq!(repo.top, fixture.root());
        assert_eq!(repo.name, "repo");
        let worktrees = Worktrees::load(&fixture.paths);
        let path = worktrees.place(1, &repo);

        worktrees.ensure(1, &repo, &path).await.unwrap();

        assert!(path.join("device/a.txt").is_file());
    }

    #[tokio::test]
    async fn a_post_checkout_hook_does_not_run() {
        let fixture = Fixture::new();
        let marker = fixture.base().join("hook-ran");
        let hook = fixture.root().join(".git/hooks/post-checkout");
        std::fs::write(&hook, format!("#!/bin/sh\necho ran >> {}\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let worktrees = Worktrees::load(&fixture.paths);

        let (path, made) = fixture.ensure(&worktrees, 1).await;

        assert_eq!(made, Ok(false));
        assert!(path.is_dir());
        assert!(!marker.exists());
    }

    #[test]
    fn a_repository_without_origin_has_no_repository_of_the_root() {
        let fixture = Fixture::new();
        assert!(repository_of(&fixture.root()).unwrap().is_some());
        git(&fixture.root(), &["remote", "remove", "origin"]);
        assert!(repository_of(&fixture.root()).unwrap().is_none());
        let outside = fixture.base().join("fora");
        std::fs::create_dir(&outside).unwrap();
        assert!(repository_of(&outside).unwrap().is_none());
    }

    #[tokio::test]
    async fn the_same_key_finds_the_same_path_after_a_reload() {
        let fixture = Fixture::new();
        let first = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&first, 5).await;

        let second = Worktrees::load(&fixture.paths);

        assert_eq!(second.place(5, &fixture.repo()), path);
    }

    #[tokio::test]
    async fn a_second_repository_with_the_same_name_gets_a_suffix() {
        let fixture = Fixture::new();
        git(&fixture.base(), &["clone", "-q", "origin.git", "outro/repo"]);
        let other = repository_of(&fixture.base().join("outro/repo")).unwrap().unwrap();
        let worktrees = Worktrees::load(&fixture.paths);
        let (first, _) = fixture.ensure(&worktrees, 4).await;

        let second = worktrees.place(4, &other);

        assert_eq!(first, worktrees.folder().join("4/repo"));
        assert_eq!(second, worktrees.folder().join("4/repo-2"));
    }

    #[tokio::test]
    async fn a_branch_checked_out_in_another_worktree_fails_with_the_git_line() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 8).await;
        git(
            &fixture.root(),
            &["worktree", "remove", "--force", path.to_str().unwrap()],
        );
        let elsewhere = fixture.base().join("outro-worktree");
        git(
            &fixture.root(),
            &["worktree", "add", "-q", elsewhere.to_str().unwrap(), "regents/task-8"],
        );

        let (_, made) = fixture.ensure(&worktrees, 8).await;

        let detail = made.unwrap_err();
        assert!(
            detail.starts_with("fatal:") && detail.contains("regents/task-8"),
            "{detail}"
        );
    }

    #[test]
    fn detail_keeps_the_whole_line_and_the_secret_is_masked_before_the_cut() {
        let secret = "s".repeat(60);
        let line = format!("fatal: {} {secret}", "x".repeat(170));
        let detail = detail(&format!("hint: algo\n{line}\n"));
        assert_eq!(detail, line);

        let redaction = crate::redact::Redaction::new([("TOKEN", secret.as_str())]);
        let shown = clip(&redaction.text(&detail));

        assert!(shown.chars().count() <= 200);
        assert!(!shown.contains(&"s".repeat(8)), "{shown}");
    }

    #[test]
    fn every_git_command_runs_with_the_c_locale() {
        let command = command(Path::new("."), &["status"]);
        let locale = command.get_envs().find(|(name, _)| *name == "LC_ALL");
        assert_eq!(locale.and_then(|(_, value)| value), Some(std::ffi::OsStr::new("C")));
    }

    #[tokio::test]
    async fn two_creations_of_the_same_key_at_once_make_one_worktree() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let repo = fixture.repo();
        let path = worktrees.place(6, &repo);

        let (first, second) = tokio::join!(worktrees.ensure(6, &repo, &path), worktrees.ensure(6, &repo, &path));

        assert_eq!((first, second), (Ok(false), Ok(false)));
        let listed = git(&fixture.root(), &["worktree", "list", "--porcelain"]);
        assert_eq!(listed.matches("branch refs/heads/regents/task-6").count(), 1);
    }

    impl Fixture {
        fn break_origin(&self) {
            let gone = self.base().join("nao-existe.git");
            git(&self.root(), &["remote", "set-url", "origin", gone.to_str().unwrap()]);
        }

        fn without_origin_head(&self) {
            git(&self.root(), &["remote", "set-head", "origin", "-d"]);
        }
    }

    #[tokio::test]
    async fn an_unreachable_origin_uses_the_known_default_branch_and_marks_stale_base() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        fixture.ensure(&worktrees, 1).await.1.unwrap();
        fixture.push_file("depois.txt");
        fixture.break_origin();

        let (path, made) = fixture.ensure(&worktrees, 2).await;

        assert_eq!(made, Ok(true));
        assert!(path.join("device/a.txt").is_file());
        assert!(!path.join("depois.txt").exists());
        assert_eq!(git(&path, &["branch", "--show-current"]), "regents/task-2");
        let again = worktrees.ensure(2, &fixture.repo(), &path).await;
        assert_eq!(again, Ok(false), "um worktree que já existe não faz fetch");
    }

    #[tokio::test]
    async fn a_clone_without_origin_head_asks_the_remote() {
        let fixture = Fixture::new();
        fixture.without_origin_head();
        let worktrees = Worktrees::load(&fixture.paths);

        let (path, made) = fixture.ensure(&worktrees, 3).await;

        assert_eq!(made, Ok(false));
        assert!(path.join("device/a.txt").is_file());
        assert_eq!(
            git(&fixture.root(), &["symbolic-ref", "refs/remotes/origin/HEAD"]),
            "refs/remotes/origin/main"
        );
    }

    #[tokio::test]
    async fn without_origin_head_and_without_the_remote_it_fails() {
        let fixture = Fixture::new();
        fixture.without_origin_head();
        fixture.break_origin();
        let worktrees = Worktrees::load(&fixture.paths);

        let (path, made) = fixture.ensure(&worktrees, 4).await;

        assert_eq!(
            made,
            Err("não achei a branch padrão do origin: confira a rede e se o origin tem uma branch, depois rode `git remote set-head origin -a` no repositório".to_owned())
        );
        assert!(!path.exists());
    }

    fn kept(repository: &str, reason: KeptReason) -> KeptWorktree {
        KeptWorktree {
            repository: repository.to_owned(),
            reason,
        }
    }

    fn never(_: &Path) -> bool {
        false
    }

    fn branches(root: &Path) -> String {
        git(root, &["branch", "--list", "regents/task-*"])
    }

    fn listed(worktrees: &Worktrees, task_id: i64) -> usize {
        worktrees
            .state()
            .entries
            .iter()
            .filter(|e| e.task_id == task_id)
            .count()
    }

    #[tokio::test]
    async fn a_clean_pushed_worktree_is_removed_and_the_branch_stays() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, []);
        assert!(!path.exists());
        assert!(!path.parent().unwrap().exists());
        assert!(branches(&fixture.root()).contains("regents/task-1"));
        assert!(!git(&fixture.root(), &["worktree", "list", "--porcelain"]).contains("worktrees/1/repo"));
        assert_eq!(listed(&worktrees, 1), 0);
        assert_eq!(
            Worktrees::load(&fixture.paths).state().entries.len(),
            0,
            "a lista gravada também"
        );
    }

    #[tokio::test]
    async fn a_changed_or_new_file_keeps_the_worktree_as_dirty() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (changed, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(changed.join("device/a.txt"), "mudou").unwrap();
        let (fresh, _) = fixture.ensure(&worktrees, 2).await;
        std::fs::write(fresh.join("novo.txt"), "n").unwrap();

        assert_eq!(worktrees.remove(1, never).await, [kept("repo", KeptReason::Dirty)]);
        assert_eq!(worktrees.remove(2, never).await, [kept("repo", KeptReason::Dirty)]);

        assert!(changed.join("device/a.txt").is_file() && fresh.join("novo.txt").is_file());
        assert_eq!(listed(&worktrees, 1) + listed(&worktrees, 2), 2);
    }

    #[tokio::test]
    async fn a_commit_missing_from_the_origin_keeps_the_worktree_as_unpushed() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join("w.txt"), "w").unwrap();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-qm", "w1"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, [kept("repo", KeptReason::Unpushed)]);
        assert!(path.join("w.txt").is_file());
        assert_eq!(listed(&worktrees, 1), 1);
    }

    #[tokio::test]
    async fn a_commit_on_the_task_branch_stays_unpushed_when_head_moved_away() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join("w.txt"), "w").unwrap();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-qm", "w1"]);
        git(&path, &["checkout", "-q", "--detach", "origin/main"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, [kept("repo", KeptReason::Unpushed)]);
        assert_eq!(listed(&worktrees, 1), 1);
    }

    #[tokio::test]
    async fn a_commit_made_on_a_detached_head_and_left_there_keeps_the_worktree() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        git(&path, &["checkout", "-q", "--detach"]);
        std::fs::write(path.join("w.txt"), "w").unwrap();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-qm", "solto"]);
        git(&path, &["checkout", "-q", "regents/task-1"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, [kept("repo", KeptReason::Unpushed)]);
        assert!(path.exists());
    }

    #[tokio::test]
    async fn a_commit_inside_a_submodule_on_a_side_branch_is_never_lost_with_the_worktree() {
        let fixture = Fixture::new();
        let library = fixture.base().join("library");
        git(&fixture.base(), &["init", "-q", "-b", "main", "library"]);
        std::fs::write(library.join("l.txt"), "l").unwrap();
        git(&library, &["add", "-A"]);
        git(&library, &["commit", "-qm", "l"]);
        let url = library.to_str().unwrap();
        git(
            &fixture.seed(),
            &["-c", "protocol.file.allow=always", "submodule", "add", "-q", url, "lib"],
        );
        git(&fixture.seed(), &["commit", "-qm", "submodule"]);
        git(&fixture.seed(), &["push", "-q", "origin", "main"]);
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        git(
            &path,
            &["-c", "protocol.file.allow=always", "submodule", "update", "--init"],
        );
        let lib = path.join("lib");
        git(&lib, &["checkout", "-q", "-b", "lado"]);
        std::fs::write(lib.join("novo.txt"), "n").unwrap();
        git(&lib, &["add", "-A"]);
        git(&lib, &["commit", "-qm", "so no submodulo"]);
        git(&lib, &["checkout", "-q", "--detach", "HEAD~1"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, [kept("repo", KeptReason::Nested)]);
        assert!(!git(&lib, &["branch", "--list", "lado"]).is_empty());
    }

    #[test]
    fn a_worktrees_json_that_cannot_be_read_is_kept_aside() {
        let fixture = Fixture::new();
        let list = fixture.paths.home().join("worktrees.json");
        std::fs::create_dir_all(fixture.paths.home()).unwrap();
        std::fs::write(&list, "{ quebrado").unwrap();

        let worktrees = Worktrees::load(&fixture.paths);

        assert!(!list.exists());
        assert_eq!(
            std::fs::read_to_string(list.with_extension("json.bad")).unwrap(),
            "{ quebrado"
        );
        assert_eq!(listed(&worktrees, 1), 0);
    }

    #[tokio::test]
    async fn a_worktree_of_the_person_with_a_missing_folder_survives_ensure_and_remove() {
        let fixture = Fixture::new();
        let stranger = fixture.base().join("volume/mywt");
        std::fs::create_dir_all(stranger.parent().unwrap()).unwrap();
        git(
            &fixture.root(),
            &["worktree", "add", "-q", "-b", "minha", stranger.to_str().unwrap()],
        );
        std::fs::rename(&stranger, fixture.base().join("volume/fora-do-ar")).unwrap();
        let worktrees = Worktrees::load(&fixture.paths);

        let (path, _) = fixture.ensure(&worktrees, 1).await;
        assert_eq!(worktrees.remove(1, never).await, []);

        assert!(!path.exists());
        assert!(git(&fixture.root(), &["worktree", "list"]).contains("mywt"));
    }

    #[tokio::test]
    async fn a_rebase_or_an_amend_after_the_push_does_not_make_the_worktree_unpushed() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join("w.txt"), "w").unwrap();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-qm", "w1"]);
        git(&path, &["commit", "-q", "--amend", "-m", "w1 melhor"]);
        git(&path, &["push", "-q", "-f", "origin", "regents/task-1"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, []);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn a_remote_configured_to_prune_does_not_turn_a_merged_branch_into_unpushed() {
        let fixture = Fixture::new();
        git(&fixture.root(), &["config", "remote.origin.prune", "true"]);
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join("w.txt"), "w").unwrap();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-qm", "w1"]);
        git(&path, &["push", "-q", "origin", "regents/task-1"]);
        git(&fixture.base().join("origin.git"), &["branch", "-D", "regents/task-1"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, []);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn an_ignored_folder_with_its_own_repository_keeps_the_worktree() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join(".git/info/exclude"), "").ok();
        let info = git(&path, &["rev-parse", "--git-path", "info/exclude"]);
        let exclude = if Path::new(&info).is_absolute() {
            PathBuf::from(&info)
        } else {
            path.join(&info)
        };
        std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
        std::fs::write(&exclude, "vendor/\n").unwrap();
        std::fs::create_dir_all(path.join("vendor")).unwrap();
        git(&path.join("vendor"), &["init", "-q", "-b", "main", "x"]);
        std::fs::write(path.join("vendor/x/p.txt"), "p").unwrap();
        git(&path.join("vendor/x"), &["add", "-A"]);
        git(&path.join("vendor/x"), &["commit", "-qm", "patch"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, [kept("repo", KeptReason::Nested)]);
        assert!(path.join("vendor/x/p.txt").is_file());
    }

    #[tokio::test]
    async fn a_worktree_missing_from_the_list_is_listed_again_by_the_next_ensure() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        worktrees.state().entries.clear();

        let again = fixture.ensure(&worktrees, 1).await;

        assert_eq!(again.0, path);
        assert_eq!(listed(&worktrees, 1), 1);
    }

    #[tokio::test]
    async fn a_pushed_branch_deleted_on_the_origin_is_still_proof_of_delivery() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join("w.txt"), "w").unwrap();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-qm", "w1"]);
        git(&path, &["push", "-q", "origin", "regents/task-1"]);
        git(&fixture.base().join("origin.git"), &["branch", "-D", "regents/task-1"]);
        git(&fixture.root(), &["fetch", "-q", "origin"]);
        git(&fixture.root(), &["config", "fetch.prune", "true"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, []);
        assert!(!path.exists());
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(fixture.root())
                .args(["rev-parse", "-q", "--verify", "origin/regents/task-1"])
                .output()
                .unwrap()
                .status
                .success(),
            "o fetch do daemon não apaga a ref origin/*"
        );
    }

    #[tokio::test]
    async fn work_written_after_the_check_is_never_deleted() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        let entry = worktrees.state().entries[0].clone();
        std::fs::write(path.join("depois.txt"), "novo").unwrap();

        assert!(worktrees.delete(&entry).await.is_some());

        assert!(path.join("depois.txt").is_file());
        assert_eq!(listed(&worktrees, 1), 1);
    }

    #[tokio::test]
    async fn a_worktree_with_an_initialized_submodule_stays_because_git_refuses_and_nothing_is_forced() {
        let fixture = Fixture::new();
        let library = fixture.base().join("library");
        git(&fixture.base(), &["init", "-q", "-b", "main", "library"]);
        std::fs::write(library.join("l.txt"), "l").unwrap();
        git(&library, &["add", "-A"]);
        git(&library, &["commit", "-qm", "l"]);
        let url = library.to_str().unwrap();
        git(
            &fixture.seed(),
            &["-c", "protocol.file.allow=always", "submodule", "add", "-q", url, "lib"],
        );
        git(&fixture.seed(), &["commit", "-qm", "submodule"]);
        git(&fixture.seed(), &["push", "-q", "origin", "main"]);
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        git(
            &path,
            &["-c", "protocol.file.allow=always", "submodule", "update", "--init"],
        );
        assert!(path.join("lib/l.txt").is_file());

        assert_eq!(worktrees.remove(1, never).await, [kept("repo", KeptReason::Nested)]);

        assert!(path.join("lib/l.txt").is_file());
        assert_eq!(listed(&worktrees, 1), 1);
    }

    #[tokio::test]
    async fn a_file_hidden_with_assume_unchanged_or_skip_worktree_keeps_the_worktree_as_dirty() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        for (task_id, marker) in [(1, "--assume-unchanged"), (2, "--skip-worktree")] {
            let (path, _) = fixture.ensure(&worktrees, task_id).await;
            git(&path, &["update-index", marker, "device/a.txt"]);
            if marker == "--assume-unchanged" {
                std::fs::write(path.join("device/a.txt"), "trabalho").unwrap();
            }

            assert_eq!(
                worktrees.remove(task_id, never).await,
                [kept("repo", KeptReason::Dirty)],
                "{marker}"
            );
            assert!(path.join("device/a.txt").is_file());
        }
    }

    #[tokio::test]
    async fn a_new_file_keeps_the_worktree_even_with_show_untracked_files_off() {
        let fixture = Fixture::new();
        git(&fixture.root(), &["config", "status.showUntrackedFiles", "no"]);
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join("novo.txt"), "n").unwrap();

        assert_eq!(worktrees.remove(1, never).await, [kept("repo", KeptReason::Dirty)]);

        assert!(path.join("novo.txt").is_file());
    }

    #[tokio::test]
    async fn work_written_after_the_check_survives_with_show_untracked_files_off() {
        let fixture = Fixture::new();
        git(&fixture.root(), &["config", "status.showUntrackedFiles", "no"]);
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        let entry = worktrees.state().entries[0].clone();
        std::fs::write(path.join("depois.txt"), "novo").unwrap();

        assert!(worktrees.delete(&entry).await.is_some());

        assert!(path.join("depois.txt").is_file());
    }

    #[tokio::test]
    async fn an_empty_folder_inside_another_repository_is_not_taken_for_the_worktree() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let repo = fixture.repo();
        let path = fixture.root().join("vazia");
        std::fs::create_dir(&path).unwrap();

        let made = worktrees.ensure(1, &repo, &path).await;

        assert_eq!(made, Ok(false));
        assert_eq!(git(&path, &["rev-parse", "--show-toplevel"]), path.to_str().unwrap());
        assert_eq!(git(&path, &["branch", "--show-current"]), "regents/task-1");
    }

    #[tokio::test]
    async fn a_run_that_starts_while_the_removal_waits_for_the_lock_keeps_the_worktree() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        let key = worktrees.state().entries[0].key();
        let lock = worktrees.lock(key);
        let holding = lock.lock().await;
        let started = std::sync::atomic::AtomicBool::new(false);
        let in_use = |_: &Path| started.load(std::sync::atomic::Ordering::SeqCst);

        let removal = worktrees.remove(1, in_use);
        let run_starts = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            started.store(true, std::sync::atomic::Ordering::SeqCst);
            drop(holding);
        };
        let (left, ()) = tokio::join!(removal, run_starts);

        assert_eq!(left, [kept("repo", KeptReason::Busy)]);
        assert!(path.is_dir());
    }

    #[tokio::test]
    async fn only_ignored_files_do_not_keep_the_worktree() {
        let fixture = Fixture::new();
        std::fs::write(fixture.seed().join(".gitignore"), "node_modules\n.env\n").unwrap();
        fixture.push_file("x.txt");
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::create_dir_all(path.join("node_modules/x")).unwrap();
        std::fs::write(path.join("node_modules/x/i.js"), "i").unwrap();
        std::fs::write(path.join(".env"), "S=1").unwrap();

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, []);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn two_repositories_of_one_task_each_report_their_own_reason() {
        let fixture = Fixture::new();
        git(&fixture.base(), &["clone", "-q", "origin.git", "outro/second"]);
        let other = repository_of(&fixture.base().join("outro/second")).unwrap().unwrap();
        let worktrees = Worktrees::load(&fixture.paths);
        let (first, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(first.join("novo.txt"), "n").unwrap();
        let second = worktrees.place(1, &other);
        worktrees.ensure(1, &other, &second).await.unwrap();
        std::fs::write(second.join("w.txt"), "w").unwrap();
        git(&second, &["add", "-A"]);
        git(&second, &["commit", "-qm", "w"]);

        let left = worktrees.remove(1, never).await;

        assert_eq!(
            left,
            [kept("repo", KeptReason::Dirty), kept("second", KeptReason::Unpushed)]
        );
    }

    #[tokio::test]
    async fn a_worktree_in_use_is_busy_and_untouched_while_the_others_go() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (busy, _) = fixture.ensure(&worktrees, 1).await;
        let repo = fixture.repo();
        let other_root = fixture.base().join("outro/second");
        git(&fixture.base(), &["clone", "-q", "origin.git", "outro/second"]);
        let other = repository_of(&other_root).unwrap().unwrap();
        let free = worktrees.place(1, &other);
        worktrees.ensure(1, &other, &free).await.unwrap();
        assert_eq!(repo.name, "repo");

        let inside = busy.join("device");
        let left = worktrees.remove(1, |path| inside.starts_with(path)).await;

        assert_eq!(left, [kept("repo", KeptReason::Busy)]);
        assert!(busy.is_dir());
        assert!(!free.exists());
    }

    #[tokio::test]
    async fn a_deleted_folder_leaves_the_list_without_an_item() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::remove_dir_all(&path).unwrap();

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, []);
        assert_eq!(listed(&worktrees, 1), 0);
        assert!(!git(&fixture.root(), &["worktree", "list", "--porcelain"]).contains("worktrees/1/repo"));
        assert!(branches(&fixture.root()).contains("regents/task-1"));
    }

    #[tokio::test]
    async fn a_git_error_during_the_check_keeps_the_worktree_as_unchecked() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join(".git"), "lixo").unwrap();

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, [kept("repo", KeptReason::Unchecked)]);
        assert!(path.join("device/a.txt").is_file());
        assert_eq!(listed(&worktrees, 1), 1);
    }

    #[tokio::test]
    async fn an_unreachable_origin_checks_against_the_last_known_state() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        fixture.break_origin();

        let left = worktrees.remove(1, never).await;

        assert_eq!(left, []);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn an_unknown_task_has_nothing_to_remove_and_a_second_request_leaves_the_same_state() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        std::fs::write(path.join("novo.txt"), "n").unwrap();

        assert_eq!(worktrees.remove(99, never).await, []);
        let first = worktrees.remove(1, never).await;
        let second = worktrees.remove(1, never).await;

        assert_eq!(first, [kept("repo", KeptReason::Dirty)]);
        assert_eq!(first, second);
        assert!(path.join("novo.txt").is_file());
    }

    #[tokio::test]
    async fn a_new_run_of_the_same_key_after_the_removal_comes_back_on_the_same_branch() {
        let fixture = Fixture::new();
        let worktrees = Worktrees::load(&fixture.paths);
        let (path, _) = fixture.ensure(&worktrees, 1).await;
        worktrees.remove(1, never).await;

        let (again, made) = fixture.ensure(&worktrees, 1).await;

        assert_eq!((again.clone(), made), (path, Ok(false)));
        assert_eq!(git(&again, &["branch", "--show-current"]), "regents/task-1");
    }
}
