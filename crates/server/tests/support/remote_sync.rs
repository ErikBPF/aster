//! Exercise the router with real Git repositories. No GitHub credentials or live targets.
use super::*;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Observed {
    branch: String,
    revision: String,
    untouched: [String; 2],
    sessions: Vec<PathBuf>,
}

impl Team {
    fn remote(&self) -> PathBuf {
        self.f().root.join("alpha.git")
    }

    fn refs(&self) -> String {
        git_output(&self.remote(), &["show-ref"])
    }

    fn other_refs(&self) -> [String; 2] {
        ["alpha-next.git", "beta.git"]
            .map(|name| git_output(&self.f().root.join(name), &["show-ref"]))
    }

    fn personal_checkout(&self) -> PathBuf {
        let root = self.f().root.join("workspaces/alpha/personal");
        let mut entries = std::fs::read_dir(root).unwrap();
        let dir = entries.next().unwrap().unwrap().path();
        assert!(entries.next().is_none());
        dir
    }

    async fn sync_sales(
        &self,
        sid: &str,
        workspace: &str,
        body: Value,
    ) -> axum::response::Response {
        call(
            &self.f().app,
            "POST",
            "/api/teams/alpha/notebooks/sales/sync",
            Some(sid),
            body,
            &[("x-aster-workspace", workspace)],
        )
        .await
    }

    async fn publish(&self, sid: &str, workspace: &str) -> String {
        let response = self.sync_sales(sid, workspace, json!({})).await;
        assert_eq!(response.status(), StatusCode::OK);
        let result = json_body(response).await;
        assert_eq!(result["status"], "synced");
        let revision = result["remote_revision"].as_str().unwrap();
        if workspace == "personal" {
            assert_eq!(
                git_output(&self.personal_checkout(), &["rev-parse", "HEAD"]),
                revision
            );
        }
        revision.to_owned()
    }

    fn target(&self) -> Value {
        json!(self.f().workspaces.target("alpha").unwrap().unwrap())
    }
}

#[given("Alice has verified membership in a team with a configured repository and default branch")]
#[given("a caller is authorized for a configured notebook repository and branch")]
#[given("the GitHub application can write the shared team repository")]
async fn member(w: &mut Contract) {
    alice(w).await;
    w.team.pinned = git_output(&w.team.remote(), &["rev-parse", "main"]);
}

#[given("Alice has no personal branch in that repository")]
fn no_personal(w: &mut Contract) {
    assert!(git_output(&w.team.remote(), &["for-each-ref", "refs/heads/personal/"]).is_empty());
}

#[when("Alice starts a notebook session")]
async fn start_personal(w: &mut Contract) {
    personal(w).await;
    let t = &mut w.team;
    t.sync.branch = git_output(&t.personal_checkout(), &["symbolic-ref", "--short", "HEAD"]);
    assert!(t.sync.branch.starts_with("personal/"));
}

#[then("Aster creates her authorized branch from the team default branch")]
#[then("Aster creates that branch from team Alpha's configured default branch")]
fn base(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(
        git_output(&t.personal_checkout(), &["rev-parse", "HEAD^"]),
        t.pinned
    );
}

#[then("another user cannot sync that branch through Aster")]
async fn foreign_sync(w: &mut Contract) {
    bob(w).await;
    let t = &w.team;
    let before = t.refs();
    let denied = t
        .sync_sales(&t.bob, "personal", json!({"branch":t.sync.branch}))
        .await;
    assert_eq!(denied.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        t.sync_sales(&t.bob, "personal", json!({})).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(t.refs(), before);
}

#[given("Alice synchronized her personal branch")]
async fn published(w: &mut Contract) {
    member(w).await;
    sync_personal(w).await;
}

#[when("Alice starts a session and synchronizes her personal branch")]
async fn sync_personal(w: &mut Contract) {
    start_personal(w).await;
    let t = &mut w.team;
    t.sync.revision = t.publish(&t.alice, "personal").await;
    exact(w);
}

#[when("Alice saves and synchronizes another notebook change")]
async fn another(w: &mut Contract) {
    let t = &mut w.team;
    let ws = ("x-aster-workspace", "personal");
    let read = call(&t.f().app, "GET", SALES, Some(&t.alice), json!({}), &[ws]).await;
    let etag = read.headers()["etag"].to_str().unwrap();
    let saved = call(
        &t.f().app,
        "PUT",
        SALES,
        Some(&t.alice),
        notebook("SELECT 45"),
        &[ws, ("if-match", etag)],
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let next = t.publish(&t.alice, "personal").await;
    assert_ne!(next, t.sync.revision);
    assert_eq!(
        git_output(&t.remote(), &["rev-parse", &format!("{next}^")]),
        t.sync.revision
    );
    t.sync.revision = next;
    exact(w);
}

#[then("the team default branch is unchanged")]
fn main_unchanged(w: &mut Contract) {
    assert_eq!(
        git_output(&w.team.remote(), &["rev-parse", "main"]),
        w.team.pinned
    );
}

#[then("promotion requires a separate pull request")]
async fn no_promotion(w: &mut Contract) {
    let t = &w.team;
    let response = t
        .sync_sales(&t.alice, "personal", json!({"branch":"main"}))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    main_unchanged(w);
}

#[when("the caller saves and successfully synchronizes a notebook")]
async fn publish_session(w: &mut Contract) {
    save(w).await;
    let t = &mut w.team;
    let dir = only_session_checkout(&t.f().root, "alpha");
    t.sync.branch = git_output(&dir, &["symbolic-ref", "--short", "HEAD"]);
    assert!(t.sync.branch.starts_with("sessions/"));
    t.sync.revision = t.publish(&t.alice, "session").await;
    assert_eq!(t.sync.revision, t.head("alpha", "HEAD"));
}

#[then("an independent checkout of the intended GitHub branch has the same notebook content")]
fn recover(w: &mut Contract) {
    let t = &w.team;
    let dest = tempfile::tempdir().unwrap();
    git(
        dest.path(),
        &[
            "clone",
            "--no-local",
            "--single-branch",
            "--branch",
            &t.sync.branch,
            t.remote().to_str().unwrap(),
            ".",
        ],
    );
    assert_eq!(
        git_output(dest.path(), &["rev-parse", "HEAD"]),
        t.sync.revision
    );
    let source = only_session_checkout(&t.f().root, "alpha");
    assert_eq!(
        std::fs::read(dest.path().join("sales.aster")).unwrap(),
        std::fs::read(source.join("sales.aster")).unwrap()
    );
}

#[then("the reported synchronized revision matches the remote commit")]
fn exact(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(
        git_output(
            &t.remote(),
            &["rev-parse", &format!("refs/heads/{}", t.sync.branch)]
        ),
        t.sync.revision
    );
}

#[given("a notebook has been committed locally")]
async fn committed(w: &mut Contract) {
    member(w).await;
    unsynced(w).await;
}

#[given("its GitHub remote cannot be updated")]
fn unavailable(w: &mut Contract) {
    std::fs::rename(w.team.remote(), w.team.f().root.join("offline.git")).unwrap();
}

#[when("synchronization is attempted")]
async fn attempt(w: &mut Contract) {
    let t = &mut w.team;
    let res = t.sync_sales(&t.alice, "session", json!({})).await;
    t.statuses.push(res.status());
    assert_ne!(json_body(res).await["status"], "synced");
}

#[then("the notebook is not reported as synchronized")]
fn failed(w: &mut Contract) {
    assert_eq!(w.team.statuses, [StatusCode::BAD_GATEWAY]);
}

#[then("its local committed content remains recoverable")]
async fn retained(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(t.head("alpha", "HEAD"), t.before);
    assert_eq!(notebook_sql(&t.f().app, SALES, &t.alice).await, "SELECT 7");
}

#[given("Alice and Bob use the same team notebook repository")]
async fn members(w: &mut Contract) {
    member(w).await;
    bob(w).await;
}

#[given("each session has a distinct authorized branch")]
async fn branches(w: &mut Contract) {
    let t = &mut w.team;
    for sid in [&t.alice, &t.bob] {
        let response = call(
            &t.f().app,
            "GET",
            "/api/teams/alpha/notebooks/base",
            Some(sid),
            json!({}),
            &[],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let mut dirs = session_checkouts(&t.f().root, "alpha");
        dirs.retain(|dir| !t.sync.sessions.contains(dir));
        assert_eq!(dirs.len(), 1);
        t.sync.sessions.extend(dirs);
    }
    let refs = t
        .sync
        .sessions
        .iter()
        .map(|dir| git_output(dir, &["symbolic-ref", "HEAD"]))
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(refs.len(), 2);
    assert!(refs
        .iter()
        .all(|name| name.starts_with("refs/heads/sessions/")));
}

#[when("Alice and Bob save and synchronize different content for notebook \"sales\"")]
async fn separate(w: &mut Contract) {
    let t = &w.team;
    for (i, (sid, sql)) in [(&t.alice, "SELECT 1"), (&t.bob, "SELECT 2")]
        .into_iter()
        .enumerate()
    {
        t.save(sid, "alpha", sql).await;
        let dir = &t.sync.sessions[i];
        let local = git_output(dir, &["rev-parse", "HEAD"]);
        let reference = git_output(dir, &["symbolic-ref", "HEAD"]);
        assert_eq!(t.publish(sid, "session").await, local);
        assert_eq!(git_output(&t.remote(), &["rev-parse", &reference]), local);
        assert_eq!(
            git_output(&t.remote(), &["for-each-ref", "refs/heads/sessions/"])
                .lines()
                .count(),
            i + 1
        );
    }
}

#[then("each branch contains its session's own notebook content")]
fn own_sql(w: &mut Contract) {
    let t = &w.team;
    for (dir, sql) in t.sync.sessions.iter().zip(["SELECT 1", "SELECT 2"]) {
        let reference = git_output(dir, &["symbolic-ref", "HEAD"]);
        assert!(
            git_output(&t.remote(), &["show", &format!("{reference}:sales.aster")]).contains(sql)
        );
    }
}

#[then("neither synchronization changes the other branch")]
fn independent(w: &mut Contract) {
    let t = &w.team;
    for dir in &t.sync.sessions {
        let reference = git_output(dir, &["symbolic-ref", "HEAD"]);
        assert_eq!(
            git_output(&t.remote(), &["rev-parse", &reference]),
            git_output(dir, &["rev-parse", "HEAD"])
        );
    }
    main_unchanged(w);
}

#[given("team Alpha and team Beta configure different GitHub repositories and default branches")]
async fn targets(w: &mut Contract) {
    teams(w).await;
    w.team.sync.untouched = w.team.other_refs();
    w.team.pinned = git_output(&w.team.remote(), &["rev-parse", "main"]);
}

#[given("Alice has verified membership in team Alpha only")]
async fn alpha(w: &mut Contract) {
    w.team.alice = verified_editor(w.team.f(), "alice", &[ALPHA]).await;
}

#[then("only team Alpha's configured repository changes")]
fn scoped(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(t.other_refs(), t.sync.untouched);
    exact(w);
}

#[then("that configuration is saved for team Alpha")]
fn configured(w: &mut Contract) {
    let target = w.team.target();
    assert_eq!(target["version"], 2);
    assert_eq!(target["repository"], "example/alpha-next");
    assert_eq!(target["default_branch"], "trunk");
}

#[given("Carol is a verified maintainer of team Beta only")]
async fn other_maintainer(w: &mut Contract) {
    teams(w).await;
    carol(w).await;
}

#[when("Bob attempts to change team Alpha's Git target")]
#[when("Carol attempts to change team Alpha's Git target")]
async fn deny_target(w: &mut Contract) {
    let t = &mut w.team;
    let before = t.target();
    let sid = if t.bob.is_empty() { &t.carol } else { &t.bob };
    let etag = format!("\"{}\"", before["version"]);
    let body = if before["version"] == 1 {
        json!({"repository":"example/alpha-next","default_branch":"trunk"})
    } else {
        json!({"repository":"example/alpha","default_branch":"main"})
    };
    let res = call(
        &t.f().app,
        "PUT",
        "/api/teams/alpha/notebook-target",
        Some(sid),
        body,
        &[("if-match", &etag)],
    )
    .await;
    t.statuses.push(res.status());
    assert_eq!(t.target(), before);
}

#[then("Aster refuses without changing the configuration")]
fn denied(w: &mut Contract) {
    assert_eq!(w.team.statuses, [StatusCode::FORBIDDEN]);
}

#[given("the caller has no verified membership in a configured team")]
async fn unaffiliated(w: &mut Contract) {
    outsider(w).await;
    w.team.before = w.team.refs();
    w.team.sync.untouched = w.team.other_refs();
}

#[when("the caller requests notebook synchronization with a team or repository parameter")]
async fn untrusted(w: &mut Contract) {
    let t = &mut w.team;
    for body in [
        json!({"team":"alpha"}),
        json!({"repository":"example/alpha"}),
    ] {
        let response = t.sync_sales(&t.alice, "session", body).await;
        t.statuses.push(response.status());
    }
}

#[then("Aster refuses without choosing a default repository")]
fn no_fallback(w: &mut Contract) {
    no_default(w);
    no_branch(w);
}

#[given("Alice is not authorized to write Bob's personal session branch")]
async fn bobs_branch(w: &mut Contract) {
    bob(w).await;
    let t = &mut w.team;
    t.save(&t.bob, "alpha", "SELECT 3").await;
    t.sync.branch = git_output(
        &only_session_checkout(&t.f().root, "alpha"),
        &["symbolic-ref", "--short", "HEAD"],
    );
    t.publish(&t.bob, "session").await;
    t.before = t.refs();
    t.sync.untouched = t.other_refs();
    save(w).await;
}

#[when("Alice requests synchronization to Bob's branch")]
async fn forged(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(
        t.sync_sales(&t.alice, "session", json!({"branch":t.sync.branch}))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
}

#[then("no GitHub write is made")]
#[then("no GitHub write is made for that request")]
fn untouched(w: &mut Contract) {
    assert_eq!(w.team.refs(), w.team.before);
    assert_eq!(w.team.other_refs(), w.team.sync.untouched);
}
