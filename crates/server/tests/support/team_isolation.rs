use super::{managed_compute::verified_session, workspace_fixture::*, Contract};
use aster_core::{
    Notebook, NotebookOwners, NotebookStore, Principal, Role, SessionRegistry, UserState,
};
use aster_server::TeamWorkspaces;
use axum::http::StatusCode;
use cucumber::{given, then, when};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[path = "remote_sync.rs"]
mod remote_sync;

const SALES: &str = "/api/teams/alpha/notebooks/sales";
const ALPHA: &str = "/teams/alpha/members";

#[derive(Default)]
pub(super) struct Team {
    fixture: Option<Fixture>,
    sync: remote_sync::Observed,
    transcripts: Vec<String>,
    pages: Vec<String>,
    helper: Option<Helper>,
    alice: String,
    second: String,
    bob: String,
    carol: String,
    before: String,
    pinned: String,
    statuses: Vec<StatusCode>,
    recovery: String,
    reopened: Option<(tempfile::TempDir, std::path::PathBuf)>,
}

impl Team {
    fn f(&self) -> &Fixture {
        self.fixture.as_ref().unwrap()
    }
    async fn save(&self, session: &str, team: &str, sql: &str) {
        let path = format!("/api/teams/{team}/notebooks/sales");
        let result = call(
            &self.f().app,
            "PUT",
            &path,
            Some(session),
            notebook(sql),
            &[("if-none-match", "*")],
        )
        .await;
        assert_eq!(result.status(), StatusCode::OK);
    }
    async fn configure(&self, session: &str, team: &str, repo: &str, branch: &str) -> StatusCode {
        call(
            &self.f().app,
            "PUT",
            &format!("/api/teams/{team}/notebook-target"),
            Some(session),
            json!({"repository":repo,"default_branch":branch}),
            &[("if-match", "\"1\"")],
        )
        .await
        .status()
    }
    fn head(&self, team: &str, rev: &str) -> String {
        git_output(
            &only_session_checkout(&self.f().root, team),
            &["rev-parse", rev],
        )
    }
}

#[given("Alpha and Beta have different allowed repositories and default branches")]
async fn teams(w: &mut Contract) {
    w.team.fixture = Some(fixture().await);
}

#[given("Alice is a verified maintainer of team Alpha")]
#[given("Alice is a verified maintainer and member of Alpha only")]
#[given("Alice is a verified maintainer and member of Alpha")]
async fn maintainer(w: &mut Contract) {
    if w.team.fixture.is_none() {
        teams(w).await;
    }
    w.team.alice = verified_editor(w.team.f(), "alice", &[ALPHA, "/teams/alpha/maintainers"]).await;
}

#[given("Carol is a verified maintainer and member of Beta only")]
#[given("Carol is a verified maintainer of Beta only")]
async fn carol(w: &mut Contract) {
    w.team.carol = verified_editor(
        w.team.f(),
        "carol",
        &["/teams/beta/members", "/teams/beta/maintainers"],
    )
    .await;
}

#[given("Bob is an ordinary member of team Alpha")]
#[given("Bob is a verified ordinary member of Alpha")]
async fn bob(w: &mut Contract) {
    w.team.bob = verified_editor(w.team.f(), "bob", &[ALPHA]).await;
}

#[when("each maintainer configures that team's target")]
async fn configure(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(
        t.configure(&t.alice, "alpha", "example/alpha", "main")
            .await,
        StatusCode::OK
    );
    assert_eq!(
        t.configure(&t.carol, "beta", "example/beta", "stable")
            .await,
        StatusCode::OK
    );
}

#[when("each creates notebook sales in their own authenticated session workspace")]
async fn create(w: &mut Contract) {
    let t = &w.team;
    t.save(&t.alice, "alpha", "SELECT 1").await;
    t.save(&t.carol, "beta", "SELECT 2").await;
}

#[then("each session branch starts from its team's configured default commit")]
fn parents(w: &mut Contract) {
    for (team, branch) in [("alpha", "main"), ("beta", "stable")] {
        assert_eq!(
            w.team.head(team, "HEAD^"),
            git_output(
                &w.team.f().root.join(format!("{team}.git")),
                &["rev-parse", branch]
            )
        );
    }
}

#[then("the two sales notebooks have independent content and commits")]
async fn independent(w: &mut Contract) {
    let t = &w.team;
    assert_ne!(t.head("alpha", "HEAD"), t.head("beta", "HEAD"));
    assert_eq!(notebook_sql(&t.f().app, SALES, &t.alice).await, "SELECT 1");
    assert_eq!(
        notebook_sql(&t.f().app, "/api/teams/beta/notebooks/sales", &t.carol).await,
        "SELECT 2"
    );
}

#[given("Alice is a verified member of Alpha only")]
#[given("Alice has a server-issued bearer session cookie")]
async fn alice(w: &mut Contract) {
    teams(w).await;
    w.team.alice = verified_editor(w.team.f(), "alice", &[ALPHA]).await;
}

#[given("Alice is a verified member of Alpha with two authenticated sessions")]
#[given("Alice has two verified authenticated sessions in Alpha")]
async fn two_sessions(w: &mut Contract) {
    alice(w).await;
    new_session(w).await;
}

#[when("each session creates notebook sales with different SQL")]
async fn save_both(w: &mut Contract) {
    let t = &w.team;
    t.save(&t.alice, "alpha", "SELECT 1").await;
    t.save(&t.second, "alpha", "SELECT 2").await;
}

#[then("each session rereads only its own sales content")]
async fn reread(w: &mut Contract) {
    let t = &w.team;
    for (session, sql) in [(&t.alice, "SELECT 1"), (&t.second, "SELECT 2")] {
        assert_eq!(notebook_sql(&t.f().app, SALES, session).await, sql);
    }
}

#[then("each session has a different server-derived branch")]
fn distinct(w: &mut Contract) {
    let dirs = session_checkouts(&w.team.f().root, "alpha");
    assert_eq!(dirs.len(), 2);
    let branch = |i: usize| git_output(&dirs[i], &["symbolic-ref", "HEAD"]);
    assert_ne!(branch(0), branch(1));
}

#[when("Alice saves notebook sales in her personal workspace from the first session")]
async fn personal(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(
        call(
            &t.f().app,
            "PUT",
            SALES,
            Some(&t.alice),
            notebook("SELECT 44"),
            &[("if-none-match", "*"), ("x-aster-workspace", "personal")]
        )
        .await
        .status(),
        StatusCode::OK
    );
}

#[then("the second session sees the same personal branch content only when selecting Personal")]
async fn shared(w: &mut Contract) {
    let t = &w.team;
    let res = call(
        &t.f().app,
        "GET",
        SALES,
        Some(&t.second),
        json!({}),
        &[("x-aster-workspace", "personal")],
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["cells"][0]["sql"], "SELECT 44");
}

#[then("its default session workspace does not silently adopt that content")]
#[then("the new session does not silently adopt the old notebook")]
async fn absent(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(
        call(&t.f().app, "GET", SALES, Some(&t.second), json!({}), &[])
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[when("Bob or Carol tries to change Alpha's target")]
async fn unauthorized(w: &mut Contract) {
    let t = &mut w.team;
    for who in [&t.bob, &t.carol] {
        let status = t
            .configure(who, "alpha", "example/alpha-next", "trunk")
            .await;
        t.statuses.push(status);
    }
}

#[then("each request is refused without changing Alpha's target")]
fn denied(w: &mut Contract) {
    assert_eq!(w.team.statuses, [StatusCode::FORBIDDEN; 2]);
    let target = w.team.f().workspaces.target("alpha").unwrap().unwrap();
    assert_eq!(target.version, 1);
    assert_eq!(target.repository, "example/alpha");
}

#[when("Alice selects Beta or supplies Bob's branch in a notebook request")]
async fn foreign(w: &mut Contract) {
    bob(w).await;
    let t = &mut w.team;
    t.save(&t.bob, "alpha", "SELECT 3").await;
    t.before = t.head("alpha", "HEAD");
    t.pinned = git_output(&t.f().root.join("beta.git"), &["show-ref"]);
    let mut forged = notebook("SELECT 4");
    forged["branch"] = json!(git_output(
        &only_session_checkout(&t.f().root, "alpha"),
        &["branch", "--show-current"]
    ));
    for (path, body) in [
        ("/api/teams/beta/notebooks/sales", notebook("SELECT 4")),
        (SALES, forged),
    ] {
        let status = call(
            &t.f().app,
            "PUT",
            path,
            Some(&t.alice),
            body,
            &[("if-none-match", "*")],
        )
        .await
        .status();
        t.statuses.push(status);
    }
}

#[then("Aster refuses before a Git write")]
fn refused(w: &mut Contract) {
    assert_eq!(
        w.team.statuses,
        [StatusCode::FORBIDDEN, StatusCode::BAD_REQUEST]
    );
}

#[then("Beta's repository and Bob's branch remain unchanged")]
async fn no_write(w: &mut Contract) {
    let t = &w.team;
    assert_eq!(t.head("alpha", "HEAD"), t.before);
    assert_eq!(notebook_sql(&t.f().app, SALES, &t.bob).await, "SELECT 3");
    assert_eq!(
        git_output(&t.f().root.join("beta.git"), &["show-ref"]),
        t.pinned
    );
    assert!(!t.f().root.join("workspaces/beta").exists());
}

#[given("a caller has no verified team membership")]
async fn outsider(w: &mut Contract) {
    teams(w).await;
    w.team.alice = verified_editor(w.team.f(), "alice", &[]).await;
}

#[when("the caller supplies group, team and repository headers")]
async fn forged_headers(w: &mut Contract) {
    let t = &mut w.team;
    for team in ["alpha", "unknown"] {
        let response = call(
            &t.f().app,
            "PUT",
            &format!("/api/teams/{team}/notebooks/sales"),
            Some(&t.alice),
            notebook("SELECT 1"),
            &[
                ("if-none-match", "*"),
                ("x-aster-groups", ALPHA),
                ("x-aster-team", "alpha"),
                ("x-aster-repository", "example/alpha"),
            ],
        )
        .await;
        t.statuses.push(response.status());
    }
}

#[then("Aster refuses without selecting a default repository")]
fn no_default(w: &mut Contract) {
    assert_eq!(w.team.statuses, [StatusCode::FORBIDDEN; 2]);
}

#[then("no branch is created")]
fn no_branch(w: &mut Contract) {
    for team in ["alpha", "beta", "unknown"] {
        assert!(!w.team.f().root.join("workspaces").join(team).exists());
    }
}

#[given("Alice has an active verified session with a cached Alpha group path")]
async fn cached(w: &mut Contract) {
    let f = fixture_with_current(Some(Arc::new(CurrentGroups(Mutex::new(vec![
        "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".into(),
    ])))))
    .await;
    w.team.alice = verified_session(f.sessions.as_ref(), "alice", vec![ALPHA.into()]).await;
    w.team.fixture = Some(f);
}

#[given("a current identity provider is configured without an Alpha UUID team policy")]
fn missing_policy(w: &mut Contract) {
    assert_eq!(w.team.f().policies["alpha"].member_claim, ALPHA);
}

#[when("Alice reads an Alpha team notebook")]
async fn read_alpha(w: &mut Contract) {
    let res = call(
        &w.team.f().app,
        "GET",
        "/api/teams/alpha/notebooks/base",
        Some(&w.team.alice),
        json!({}),
        &[],
    )
    .await;
    w.team.statuses.push(res.status());
}

#[then("Aster refuses before selecting the workspace checkout")]
fn no_checkout(w: &mut Contract) {
    assert_eq!(w.team.statuses, [StatusCode::FORBIDDEN]);
    no_branch(w);
}

#[given("a legacy notebook exists and team workspaces are active")]
#[given("a notebook is committed in the V2a legacy checkout without an owner")]
async fn legacy(w: &mut Contract) {
    alice(w).await;
    let legacy = Notebook {
        context: None,
        id: "sales".into(),
        title: "Legacy canary".into(),
        engine: None,
        cells: vec![],
    };
    w.team.before = w.team.f()._legacy.save(&legacy, "alice").await.unwrap();
    unassigned(w).await;
}

#[when("Alice requests the unqualified REST or Connect notebook list or read route")]
async fn unqualified(w: &mut Contract) {
    let t = &mut w.team;
    for (method, path, body) in [
        ("GET", "/api/notebooks", json!({})),
        ("GET", "/api/notebooks/sales", json!({})),
        ("POST", "/aster.v1.Aster/ListNotebooks", json!({})),
        ("POST", "/aster.v1.Aster/GetNotebook", json!({"id":"sales"})),
    ] {
        let result = call(
            &t.f().app,
            method,
            path,
            Some(&t.alice),
            body,
            &[("connect-protocol-version", "1")],
        )
        .await;
        t.statuses.push(result.status());
        let bytes = axum::body::to_bytes(result.into_body(), 1 << 20)
            .await
            .unwrap();
        let body = String::from_utf8_lossy(&bytes);
        assert!(!body.contains("sales") && !body.contains("Legacy canary"));
    }
}

#[then("Aster refuses before exposing legacy notebook IDs or content")]
fn no_legacy(w: &mut Contract) {
    assert_eq!(w.team.statuses, [StatusCode::FORBIDDEN; 4]);
}

#[when("Alice opens a team workspace with the same notebook ID")]
async fn team_copy(w: &mut Contract) {
    let t = &mut w.team;
    let result = call(&t.f().app, "GET", SALES, Some(&t.alice), json!({}), &[]).await;
    t.statuses.push(result.status());
}

#[then("the legacy notebook remains unassigned and unchanged")]
async fn unassigned(w: &mut Contract) {
    let f = w.team.f();
    assert!(f
        .owners
        .record(&f._legacy.source_key(), "sales")
        .await
        .unwrap()
        .is_none());
    assert_eq!(git_output(&f.dir, &["rev-parse", "HEAD"]), w.team.before);
    assert_eq!(f._legacy.get("sales").await.unwrap().title, "Legacy canary");
}

#[then("any copy into the team workspace requires explicit owner migration")]
fn no_implicit_copy(w: &mut Contract) {
    assert_eq!(w.team.statuses, [StatusCode::NOT_FOUND]);
    assert!(!only_session_checkout(&w.team.f().root, "alpha")
        .join("sales.aster")
        .exists());
}

#[given("Alpha's configured target records one verified default commit")]
async fn pinned(w: &mut Contract) {
    alice(w).await;
    w.team.pinned = w
        .team
        .f()
        .workspaces
        .target("alpha")
        .unwrap()
        .unwrap()
        .default_commit
        .unwrap();
}

#[given("the upstream default branch advances before Alice's first notebook save")]
fn advance(w: &mut Contract) {
    let seed = w.team.f().root.join("alpha-seed");
    git(&seed, &["commit", "--allow-empty", "-qm", "advance"]);
    git(&seed, &["push", "-q", "origin", "main"]);
    assert_ne!(git_output(&seed, &["rev-parse", "HEAD"]), w.team.pinned);
}

#[when("Alice creates her session workspace")]
#[when("Alice saves in her session workspace")]
async fn save(w: &mut Contract) {
    w.team.save(&w.team.alice, "alpha", "SELECT 7").await;
}

#[then("its first commit descends from the recorded default commit")]
fn ancestor(w: &mut Contract) {
    assert_eq!(w.team.head("alpha", "HEAD^"), w.team.pinned);
}

#[then("no Git ref or checkout path contains the bearer cookie value")]
fn private(w: &mut Contract) {
    let dir = only_session_checkout(&w.team.f().root, "alpha");
    let refs = git_output(&dir, &["for-each-ref", "--format=%(refname)"]);
    assert!(!refs.is_empty() && !refs.contains(&w.team.alice));
    assert!(!dir.to_string_lossy().contains(&w.team.alice));
}

#[given("Alice's session branch was seeded from Alpha's configured default commit")]
async fn seeded(w: &mut Contract) {
    maintainer(w).await;
    w.team.pinned = w
        .team
        .f()
        .workspaces
        .target("alpha")
        .unwrap()
        .unwrap()
        .default_commit
        .unwrap();
    assert_eq!(
        notebook_sql(
            &w.team.f().app,
            "/api/teams/alpha/notebooks/base",
            &w.team.alice
        )
        .await,
        "SELECT 101"
    );
}

#[given("Alice has an unsynced notebook commit")]
async fn unsynced(w: &mut Contract) {
    save(w).await;
    w.team.before = w.team.head("alpha", "HEAD");
}

#[when("Alice configures team Alpha's repository and default branch")]
#[when("Alpha's maintainer changes the repository and default branch")]
async fn change(w: &mut Contract) {
    assert_eq!(
        w.team
            .configure(&w.team.alice, "alpha", "example/alpha-next", "trunk")
            .await,
        StatusCode::OK
    );
}

#[when("the server reopens Alice's existing workspace")]
async fn reopen(w: &mut Contract) {
    new_session(w).await;
    let t = &mut w.team;
    let f = t.fixture.take().unwrap();
    let Fixture {
        temp,
        root,
        policies,
        ..
    } = f;
    drop((f.app, f.workspaces, f._legacy));
    let reopened = TeamWorkspaces::new(root.join("workspaces"), policies).unwrap();
    let principal = Principal {
        subject: "alice".into(),
        roles: vec![Role::Editor],
        groups: vec![ALPHA.into()],
        user_uuid: None,
        display_name: None,
    };
    let old = reopened
        .workspace("alpha", &principal, &t.alice, false)
        .unwrap();
    assert_eq!(old.get("sales").await.unwrap().cells[0].sql, "SELECT 7");
    let dir = only_session_checkout(&root, "alpha");
    let metadata: Value =
        serde_json::from_slice(&std::fs::read(dir.join(".git/aster.workspace.json")).unwrap())
            .unwrap();
    assert_eq!(metadata["repository"], "example/alpha");
    assert_eq!(metadata["version"], 1);
    assert_eq!(metadata["default_commit"], t.pinned);
    assert_eq!(git_output(&dir, &["rev-parse", "HEAD"]), t.before);
    let fresh = reopened
        .workspace("alpha", &principal, &t.second, false)
        .unwrap();
    assert_eq!(fresh.get("base").await.unwrap().cells[0].sql, "SELECT 303");
    assert!(fresh.get("sales").await.is_err());
    t.reopened = Some((temp, dir));
}

#[then("Alice's branch remains bound to its original repository, commit and target version")]
fn original(w: &mut Contract) {
    let (_, old) = w.team.reopened.as_ref().unwrap();
    assert_eq!(git_output(old, &["rev-parse", "HEAD^"]), w.team.pinned);
}

#[then("a new session starts only from the new target")]
fn fresh_origin(w: &mut Contract) {
    let (temp, old) = w.team.reopened.as_ref().unwrap();
    let root = temp.path();
    let dirs = session_checkouts(root, "alpha");
    assert_eq!(dirs.len(), 2);
    let fresh = dirs.iter().find(|p| *p != old).unwrap();
    assert_eq!(
        git_output(fresh, &["rev-parse", "HEAD"]),
        git_output(&root.join("alpha-next.git"), &["rev-parse", "trunk"])
    );
}

#[given("Alice saved an unsynced notebook in an expired session branch")]
async fn expired(w: &mut Contract) {
    alice(w).await;
    save(w).await;
    w.team.f().sessions.revoke(&w.team.alice).await.unwrap();
    assert_eq!(
        call(
            &w.team.f().app,
            "GET",
            SALES,
            Some(&w.team.alice),
            json!({}),
            &[]
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
}

#[when("Alice signs in with a new verified session")]
async fn new_session(w: &mut Contract) {
    w.team.second = verified_editor(w.team.f(), "alice", &[ALPHA]).await;
}

#[then("Alice can inspect the old notebook through an explicit recovery path")]
async fn recovery(w: &mut Contract) {
    let t = &mut w.team;
    let list = call(
        &t.f().app,
        "GET",
        "/api/teams/alpha/recovery/sessions",
        Some(&t.second),
        json!({}),
        &[],
    )
    .await;
    assert_eq!(list.status(), StatusCode::OK);
    let rows = json_body(list).await;
    let key = rows[0]["session_key"].as_str().unwrap();
    t.recovery = format!("/api/teams/alpha/recovery/sessions/{key}/notebooks/sales");
    assert_eq!(
        notebook_sql(&t.f().app, &t.recovery, &t.second).await,
        "SELECT 7"
    );
}

#[then("Bob cannot inspect Alice's recovery branch")]
async fn bob_denied(w: &mut Contract) {
    bob(w).await;
    let t = &w.team;
    assert_eq!(
        call(&t.f().app, "GET", &t.recovery, Some(&t.bob), json!({}), &[])
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

impl Drop for Team {
    fn drop(&mut self) {
        if let Some((_, task)) = &self.helper {
            task.abort();
        }
    }
}

impl Team {
    fn contexts(&self) -> [(&str, &str, &str); 3] {
        [
            ("alpha", &self.alice, "alpha"),
            ("beta", &self.alice, "beta"),
            ("alpha", &self.second, "beta"),
        ]
    }
    async fn context(&self, team: &str, session: &str, kind: &str, workspace: &str) -> Value {
        let response = call(
            &self.f().app,
            "GET",
            &format!("/api/teams/{team}/notebooks/base/{kind}"),
            Some(session),
            json!({}),
            &[("x-aster-workspace", workspace)],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        json_body(response).await
    }
    async fn turn(&self, session: &str, notebook: &str) -> StatusCode {
        call(&self.f().app,"POST","/aster.v1.Aster/SendMessage",Some(session),
            json!({"notebook":notebook,"team":"alpha","workspace":"session","helper":"go","prompt":"Explain","expectedRevision":"0"}),
            &[("connect-protocol-version","1")]).await.status()
    }
}
#[given("Alice has the same notebook ID in Alpha, Beta and two Alpha sessions")]
#[given("Alice has notebook base in Alpha's session and personal workspaces")]
async fn base_context(w: &mut Contract) {
    let t = &mut w.team;
    t.fixture = Some(fixture().await);
    t.alice = verified_editor(t.f(), "alice", &[ALPHA, "/teams/beta/members"]).await;
    t.second = verified_editor(t.f(), "alice", &[ALPHA, "/teams/beta/members"]).await;
}

#[when("Alice opens each notebook's conversation")]
async fn open_conversations(w: &mut Contract) {
    let t = &mut w.team;

    let mut ids = Vec::new();
    for (team, session, _) in t.contexts() {
        ids.push(
            t.context(team, session, "conversation", "session").await["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    t.transcripts = ids;
}

#[then("each team and session has a distinct private transcript")]
async fn private_ids(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(
        t.transcripts
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        3
    );
}

#[then("no request-supplied branch or workspace key can select another transcript")]
async fn invalid_context(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(
        call(
            &t.f().app,
            "GET",
            "/api/teams/alpha/notebooks/base/conversation",
            Some(&t.alice),
            json!({}),
            &[("x-aster-workspace", "sessions/other")]
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
}

#[given("Alice registered two personal helpers and has the same notebook ID in two teams")]
async fn two_helpers(w: &mut Contract) {
    let t = &mut w.team;
    t.fixture = Some(model_fixture().await);
    t.alice = verified_editor(t.f(), "alice", &[ALPHA, "/teams/beta/members"]).await;
    t.second = verified_editor(t.f(), "alice", &[ALPHA, "/teams/beta/members"]).await;
    for helper in ["alpha", "beta"] {
        assert_eq!(
            call(
                &t.f().app,
                "PUT",
                &format!("/api/llm/{helper}"),
                Some(&t.alice),
                json!({"base_url":"http://127.0.0.1:9/v1","model":helper,"api_key":"fake"}),
                &[]
            )
            .await
            .status(),
            StatusCode::OK
        );
    }
    let state = &t.f().user_state;
    state.put_helper("alice", "base", "alpha").await.unwrap();
    assert_eq!(
        state.get_helper("alice", "base").await.unwrap().as_deref(),
        Some("alpha")
    );
    for (team, session, _) in t.contexts() {
        assert_eq!(
            t.context(team, session, "helper", "session").await,
            json!({"helper":null})
        );
    }
}

#[when("Alice selects different helpers for each team and Alpha session")]
async fn select_helpers(w: &mut Contract) {
    let t = &mut w.team;
    for (team, session, helper) in t.contexts() {
        assert_eq!(
            call(
                &t.f().app,
                "PUT",
                &format!("/api/teams/{team}/notebooks/base/helper"),
                Some(session),
                json!({"helper":helper}),
                &[]
            )
            .await
            .status(),
            StatusCode::OK
        );
    }
}

#[then("each notebook workspace retains only its own helper choice")]
async fn own_choices(w: &mut Contract) {
    let t = &mut w.team;
    for (team, session, helper) in t.contexts() {
        assert_eq!(
            t.context(team, session, "helper", "session").await["helper"],
            helper
        );
    }
}

#[then("a legacy unqualified helper choice cannot leak into a team workspace")]
async fn no_unqualified(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(
        call(
            &t.f().app,
            "PUT",
            "/api/notebooks/base/helper",
            Some(&t.alice),
            json!({"helper":"beta"}),
            &[]
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        t.f()
            .user_state
            .get_helper("alice", "base")
            .await
            .unwrap()
            .as_deref(),
        Some("alpha")
    );
    own_choices(w).await;
}

#[given("Alice has notebook base in Alpha and Beta session workspaces")]
#[given("Alice has notebook base in Alpha and an available helper")]
async fn connect_setup(w: &mut Contract) {
    let t = &mut w.team;
    t.fixture = Some(model_fixture().await);
    t.alice = verified_editor(t.f(), "alice", &[ALPHA, "/teams/beta/members"]).await;
    t.helper = Some(start_helper(t.f(), Some(&t.alice)).await);
}

#[when("Alice sends a Connect chat turn for Alpha using her current session")]
async fn chat(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(t.turn(&t.alice, "base").await, StatusCode::OK);
}

#[when("Alice selects a Connect helper for that workspace")]
async fn connect_select(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(
        call(
            &t.f().app,
            "POST",
            "/aster.v1.Aster/PutNotebookHelper",
            Some(&t.alice),
            json!({"notebook":"base","team":"alpha","workspace":"session","helper":"go"}),
            &[("connect-protocol-version", "1")]
        )
        .await
        .status(),
        StatusCode::OK
    );
}

#[then("Alpha REST reads the new conversation and helper choice")]
async fn alpha_context(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(
        t.context("alpha", &t.alice, "conversation", "session")
            .await["revision"],
        1
    );
    assert_eq!(
        t.context("alpha", &t.alice, "helper", "session").await["helper"],
        "go"
    );
    assert_eq!(
        t.helper
            .as_ref()
            .unwrap()
            .0
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
}

#[then("Beta REST reads neither Alpha's turn nor its helper choice")]
async fn beta_context(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(
        t.context("beta", &t.alice, "conversation", "session").await["revision"],
        0
    );
    assert!(t.context("beta", &t.alice, "helper", "session").await["helper"].is_null());
}

#[when("a foreign member, revoked session, or missing notebook requests a Connect turn")]
async fn denied_chat(w: &mut Contract) {
    let t = &mut w.team;
    let bob = verified_editor(t.f(), "bob", &["/teams/beta/members"]).await;
    let revoked = verified_editor(t.f(), "revoked", &[ALPHA]).await;
    t.f().sessions.revoke(&revoked).await.unwrap();
    assert_eq!(t.turn(&bob, "base").await, StatusCode::FORBIDDEN);
    assert_eq!(t.turn(&revoked, "base").await, StatusCode::FORBIDDEN);
    assert_eq!(t.turn(&t.alice, "missing").await, StatusCode::NOT_FOUND);
}

#[then("Aster refuses before calling the helper or appending a turn")]
async fn no_turn(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(
        t.helper
            .as_ref()
            .unwrap()
            .0
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    assert_eq!(
        t.context("alpha", &t.alice, "conversation", "session")
            .await["revision"],
        0
    );
}

#[when("Alice opens the team notebook page and switches between Session and Personal")]
async fn switch_pages(w: &mut Contract) {
    let t = &mut w.team;
    for ws in ["session", "personal"] {
        let response = call(
            &t.f().app,
            "GET",
            &format!("/teams/alpha/notebooks/base?workspace={ws}"),
            Some(&t.alice),
            json!({}),
            &[],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        t.pages.push(
            String::from_utf8(
                axum::body::to_bytes(response.into_body(), 1 << 20)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap(),
        );
    }
}

#[then(
    "the page identifies the selected workspace without accepting a Git branch from the browser"
)]
async fn check_pages(w: &mut Contract) {
    let t = &mut w.team;
    assert_eq!(t.pages.len(), 2);
    for (page, ws) in t.pages.iter().zip(["session", "personal"]) {
        assert!(
            page.contains("data-team=\"alpha\"")
                && page.contains(&format!("data-workspace=\"{ws}\""))
        );
        assert!(!page.contains("data-branch="));
    }
}

#[then("Save commits locally while a separate Sync action targets that workspace")]
async fn browser_save(w: &mut Contract) {
    let t = &mut w.team;
    let remote = t.f().root.join("alpha.git");
    let path = "/api/teams/alpha/notebooks/base";
    for ws in ["session", "personal"] {
        let headers = [("x-aster-workspace", ws)];
        let get = call(&t.f().app, "GET", path, Some(&t.alice), json!({}), &headers).await;
        let etag = get.headers()["etag"].to_str().unwrap();
        let before = git_output(&remote, &["show-ref"]);
        let mut data = notebook(&format!("SELECT '{ws}'"));
        data["id"] = json!("base");
        let put = call(
            &t.f().app,
            "PUT",
            path,
            Some(&t.alice),
            data,
            &[headers[0], ("if-match", etag)],
        )
        .await;
        assert_eq!(put.status(), StatusCode::OK);
        let saved = json_body(put).await;
        assert_eq!(before, git_output(&remote, &["show-ref"]));
        let sync = call(
            &t.f().app,
            "POST",
            &format!("{path}/sync"),
            Some(&t.alice),
            json!({}),
            &headers,
        )
        .await;
        assert_eq!(sync.status(), StatusCode::OK);
        assert_eq!(json_body(sync).await["remote_revision"], saved["revision"]);
        assert_ne!(before, git_output(&remote, &["show-ref"]));
    }
}

#[then("chat and helper choice use the same team and workspace context")]
async fn browser_context(w: &mut Contract) {
    let t = &mut w.team;
    let mut ids = std::collections::HashSet::new();
    for ws in ["session", "personal"] {
        ids.insert(
            t.context("alpha", &t.alice, "conversation", ws).await["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
        assert!(t.context("alpha", &t.alice, "helper", ws).await["helper"].is_null());
    }
    assert_eq!(ids.len(), 2);
}
