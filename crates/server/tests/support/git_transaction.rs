use super::{Contract, GitNotebookStore, Notebook, NotebookStore};
use aster_core::{Cell, CoreError};
use cucumber::{given, then, when};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::PathBuf,
    process::Command,
};

const BRANCH: &str = "session/alice";

#[derive(Default)]
pub(super) struct Transaction {
    dir: PathBuf,
    temp: Option<tempfile::TempDir>,
    store: Option<GitNotebookStore>,
    first: String,
    revisions: Vec<String>,
    owner: Option<fs::File>,
    clone: Option<GitNotebookStore>,
}

fn note(id: &str) -> Notebook {
    Notebook {
        context: None,
        id: id.into(),
        title: "T".into(),
        engine: None,
        cells: vec![Cell {
            id: "c1".into(),
            sql: "SELECT 1".into(),
            engine: None,
            metadata: Default::default(),
        }],
    }
}

impl Transaction {
    fn init_dir(&mut self) {
        let temp = tempfile::tempdir().unwrap();
        self.dir = temp.path().join("repo");
        self.temp = Some(temp);
    }

    fn git(&self, args: &[&str]) -> String {
        super::workspace_fixture::git_output(&self.dir, args)
    }

    fn store(&self) -> &GitNotebookStore {
        self.store.as_ref().unwrap()
    }

    fn probe(&self, blocked: bool) {
        // Cargo can replace the running binary during a concurrent build.
        #[cfg(target_os = "linux")]
        let executable = "/proc/self/exe";
        #[cfg(not(target_os = "linux"))]
        let executable = std::env::current_exe().unwrap();
        let out = Command::new(executable)
            .arg("--probe-checkout")
            .arg(&self.dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            if blocked { "locked" } else { "opened" }
        );
    }
}

// Run a real second process. The Cucumber binary has no libtest harness.
pub(super) fn probe_checkout(dir: PathBuf) {
    match GitNotebookStore::open(dir, "session/bob") {
        Ok(_) => println!("opened"),
        Err(CoreError::Storage(reason)) if reason == "notebook checkout already in use" => {
            println!("locked")
        }
        _ => panic!("unexpected checkout error"),
    }
}

#[given("Aster owns a notebook checkout")]
fn opened(w: &mut Contract) {
    w.tx.init_dir();
    w.tx.store = Some(GitNotebookStore::open(&w.tx.dir, BRANCH).unwrap());
}

#[given("a notebook was committed on a session branch")]
async fn committed(w: &mut Contract) {
    opened(w);
    w.tx.first = w.tx.store().save(&note("sales"), "alice").await.unwrap();
}

#[given("a committed notebook has a different working file")]
async fn dirty(w: &mut Contract) {
    committed(w).await;
    fs::write(w.tx.dir.join("sales.aster"), "drift").unwrap();
}

#[when("the same notebook is saved again")]
#[when("the committed content is saved again")]
async fn repeat(w: &mut Contract) {
    let revision = w.tx.store().save(&note("sales"), "alice").await.unwrap();
    w.tx.revisions.push(revision);
}

#[then("the revision and commit count are unchanged")]
fn unchanged(w: &mut Contract) {
    assert_eq!(w.tx.revisions.as_slice(), std::slice::from_ref(&w.tx.first));
    assert_eq!(w.tx.git(&["rev-list", "--count", "HEAD"]), "1");
}

#[then("the revision is unchanged and the working file matches the commit")]
fn repaired(w: &mut Contract) {
    unchanged(w);
    assert_eq!(
        fs::read_to_string(w.tx.dir.join("sales.aster")).unwrap(),
        note("sales").to_text()
    );
    assert!(w.tx.git(&["status", "--porcelain"]).is_empty());
}

#[when("a later save fails to commit")]
async fn rejected(w: &mut Contract) {
    fs::write(w.tx.dir.join(".git/refs/heads/session/alice.lock"), "held").unwrap();
    let mut changed = note("sales");
    changed.cells[0].sql = "SELECT 2".into();
    assert!(w.tx.store().save(&changed, "alice").await.is_err());
}

#[then("the original notebook remains readable")]
async fn readable(w: &mut Contract) {
    assert_eq!(
        w.tx.store().get("sales").await.unwrap().to_text(),
        note("sales").to_text()
    );
    assert!(w.tx.git(&["status", "--porcelain"]).is_empty());
}

#[then("the branch revision is unchanged")]
fn head(w: &mut Contract) {
    assert_eq!(w.tx.git(&["rev-parse", "HEAD"]), w.tx.first);
}

#[given("an unrelated file is staged in the notebook checkout")]
fn unrelated(w: &mut Contract) {
    opened(w);
    fs::write(w.tx.dir.join("unrelated"), "other").unwrap();
    w.tx.git(&["add", "unrelated"]);
}

#[when("two distinct notebooks are saved concurrently")]
async fn concurrent(w: &mut Contract) {
    let store = w.tx.store();
    let (a, b) = (note("a"), note("b"));
    let (left, right) = tokio::join!(store.save(&a, "alice"), store.save(&b, "alice"));
    w.tx.revisions = vec![left.unwrap(), right.unwrap()];
}

#[then("each returned revision changes only its own notebook")]
fn files(w: &mut Contract) {
    assert_eq!(w.tx.revisions.len(), 2);
    for (id, rev) in ["a", "b"].iter().zip(&w.tx.revisions) {
        assert_eq!(
            w.tx.git(&[
                "diff-tree",
                "--root",
                "--no-commit-id",
                "--name-only",
                "-r",
                rev
            ]),
            format!("{id}.aster")
        );
    }
}

#[then("the unrelated file remains staged")]
fn still_staged(w: &mut Contract) {
    assert_eq!(w.tx.git(&["diff", "--cached", "--name-only"]), "unrelated");
    assert_eq!(w.tx.git(&["show", ":unrelated"]), "other");
}

#[given("another tool staged the target notebook")]
fn staged(w: &mut Contract) {
    opened(w);
    let path = w.tx.dir.join("sales.aster");
    fs::write(&path, "staged").unwrap();
    w.tx.git(&["add", "sales.aster"]);
    fs::write(path, "working").unwrap();
}

#[when("a save is attempted")]
async fn try_save(w: &mut Contract) {
    assert!(matches!(
        w.tx.store().save(&note("sales"), "alice").await,
        Err(CoreError::Conflict(_))
    ));
}

#[then("the save is refused without changing the staged or working version")]
fn preserved(w: &mut Contract) {
    assert_eq!(w.tx.git(&["show", ":sales.aster"]), "staged");
    assert_eq!(
        fs::read_to_string(w.tx.dir.join("sales.aster")).unwrap(),
        "working"
    );
}

#[given("an existing notebook checkout has executable Git hooks")]
async fn hooks(w: &mut Contract) {
    committed(w).await;
    w.tx.store = None;
    let hooks = w.tx.dir.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for name in ["post-checkout", "pre-commit"] {
        let path = hooks.join(name);
        fs::write(&path, "#!/bin/sh\ntouch hook-ran\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[when("Aster opens the checkout and saves a notebook")]
async fn reopen(w: &mut Contract) {
    w.tx.store = Some(GitNotebookStore::open(&w.tx.dir, BRANCH).unwrap());
    assert!(w.tx.dir.join(".git/hooks/pre-commit").is_file());
    w.tx.store().save(&note("other"), "alice").await.unwrap();
}

#[then("neither checkout nor commit hooks execute")]
fn no_hooks(w: &mut Contract) {
    assert!(!w.tx.dir.join("hook-ran").exists());
}

#[given("a notebook file points to data outside the checkout")]
fn linked(w: &mut Contract) {
    opened(w);
    let outside = w.tx.dir.join("../outside");
    fs::write(&outside, "original").unwrap();
    symlink(outside, w.tx.dir.join("sales.aster")).unwrap();
}

#[when("Aster attempts to save that notebook")]
async fn save_link(w: &mut Contract) {
    assert!(w.tx.store().save(&note("sales"), "alice").await.is_err());
}

#[then("the outside data remains unchanged")]
fn outside(w: &mut Contract) {
    assert_eq!(
        fs::read_to_string(w.tx.dir.join("../outside")).unwrap(),
        "original"
    );
}

#[given("a process holds the Git administrative checkout lock")]
fn locked(w: &mut Contract) {
    w.tx.init_dir();
    fs::create_dir_all(w.tx.dir.join(".git")).unwrap();
    let lock = fs::File::create(w.tx.dir.join(".git/aster.lock")).unwrap();
    lock.try_lock().unwrap();
    w.tx.owner = Some(lock);
}

#[when("another process opens the checkout before Git initialization")]
fn before_init(w: &mut Contract) {
    w.tx.probe(true);
}

#[then("the open is refused without initializing Git")]
fn no_init(w: &mut Contract) {
    assert!(!w.tx.dir.join(".git/HEAD").exists());
}

#[then("a later open succeeds after the owner releases the lock")]
fn release(w: &mut Contract) {
    w.tx.owner = None;
    w.tx.probe(false);
    assert!(w.tx.dir.join(".git/HEAD").is_file());
}

#[given("two in-process clones share a notebook checkout")]
fn clones(w: &mut Contract) {
    opened(w);
    w.tx.clone = w.tx.store.clone();
}

#[when("the original store closes and another process opens a different branch")]
fn close(w: &mut Contract) {
    w.tx.store = None;
    w.tx.probe(true);
}

#[then("the open is refused without switching branches")]
fn branch(w: &mut Contract) {
    assert_eq!(w.tx.git(&["symbolic-ref", "--short", "HEAD"]), BRANCH);
}

#[then("the control file is outside the tracked worktree")]
#[then("its control file is in that worktree's Git administrative directory")]
fn admin(w: &mut Contract) {
    let dir = PathBuf::from(w.tx.git(&["rev-parse", "--absolute-git-dir"]));
    assert!(dir.join("aster.lock").is_file());
    assert!(!w.tx.dir.join(".aster.lock").exists());
}

#[then("the other process can open the checkout after the final clone closes")]
fn final_close(w: &mut Contract) {
    w.tx.clone = None;
    w.tx.probe(false);
    assert_eq!(
        w.tx.git(&["symbolic-ref", "--short", "HEAD"]),
        "session/bob"
    );
}

#[when("Git removes ignored and untracked working files")]
fn clean(w: &mut Contract) {
    fs::write(w.tx.dir.join("scratch"), "untracked").unwrap();
    w.tx.git(&["clean", "-fdx"]);
    assert!(!w.tx.dir.join("scratch").exists());
}

#[then("another process still cannot open the checkout")]
fn blocked(w: &mut Contract) {
    w.tx.probe(true);
}

#[given("a notebook checkout is a linked Git worktree")]
async fn worktree(w: &mut Contract) {
    committed(w).await;
    w.tx.store = None;
    w.tx.git(&["worktree", "add", "-q", "-b", "session/bob", "linked"]);
    w.tx.dir.push("linked");
    assert!(w.tx.dir.join(".git").is_file());
}

#[when("Aster opens that checkout")]
fn linked_open(w: &mut Contract) {
    w.tx.store = Some(GitNotebookStore::open(&w.tx.dir, "session/bob").unwrap());
}
