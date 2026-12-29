//! Browser and stdio suites exercise several outcomes in one process. Match the
//! individual success line so a filtered or skipped case cannot pass silently.
use super::Contract;
use cucumber::then;
use tokio::sync::OnceCell;

async fn fixture(script: &str, args: &[&str]) -> String {
    let result = tokio::process::Command::new("python3")
        .arg(script)
        .args(args)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .env_remove("PYTHONOPTIMIZE")
        .output()
        .await
        .expect("start analysis fixture");
    assert!(
        result.status.success(),
        "{script}: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).expect("UTF-8 fixture output")
}

async fn verify(output: &OnceCell<String>, script: &str, marker: &str) {
    let lines = output.get_or_init(|| fixture(script, &[])).await;
    expect_marker(lines, script, marker);
}

fn expect_marker(lines: &str, script: &str, marker: &str) {
    assert_eq!(
        lines.lines().filter(|line| *line == marker).count(),
        1,
        "{script}: {marker}"
    );
}

async fn questions(marker: &str) {
    static OUTPUT: OnceCell<String> = OnceCell::const_new();
    verify(&OUTPUT, "tests/catalog-ask-browser.py", marker).await;
}

#[then("the catalog question opens for review without model contact or execution")]
async fn ask(_: &mut Contract) {
    questions("CATALOG_ASK_OK handoff").await;
}

#[then("a changed target stops the pending question before transmission")]
async fn switch(_: &mut Contract) {
    questions("CATALOG_ASK_OK switch").await;
}

#[then("the assistant receives no changed cell SQL before review")]
async fn edit(_: &mut Contract) {
    questions("CATALOG_ASK_OK cell").await;
}

const CATALOG_BROWSER: &str = "tests/catalog-navigation-browser.py";

async fn catalog(marker: &str) {
    static OUTPUT: OnceCell<String> = OnceCell::const_new();
    verify(&OUTPUT, CATALOG_BROWSER, marker).await;
}

// A checkout belongs to one scenario. Replay only its public response data in
// that browser case instead of sharing a synthetic history or asset list.
async fn catalog_handoff(case: &str, data: &serde_json::Value) {
    let lines = fixture(CATALOG_BROWSER, &[case, &data.to_string()]).await;
    expect_marker(&lines, CATALOG_BROWSER, &format!("PASS {case}"));
}

#[then("the rail lists visible catalogs, schemas, child schemas and tables, replaces empty toggles with a message and opens Details, Docs, History and Permissions for a table")]
async fn nested_expansion(_: &mut Contract) {
    catalog("PASS nested_expansion").await;
}

#[then("a nested table URL expands each ancestor schema and selects the table in the detail pane")]
async fn nested_deep_link(_: &mut Contract) {
    catalog("PASS nested_deep_link").await;
}

#[then("table details show format, location and observed columns and permissions show bound engines and grant states without raw credentials")]
async fn table_permissions(_: &mut Contract) {
    catalog("PASS table_permissions").await;
}

#[then("after saving, the preview renders sanitized Markdown and Mermaid, History lists that commit and older revisions open read-only")]
async fn versioned_docs(world: &mut Contract) {
    let commit = &world.json.as_ref().expect("detail")["history"]["docs"][0];
    assert_eq!(commit["author"], "alice");
    assert_eq!(
        commit["oid"].as_str().unwrap(),
        world.catalog_first_revision.as_deref().unwrap()
    );
    catalog_handoff("versioned_docs", commit).await;
}

#[then("the image gallery renders the listed PNG without offering the text file")]
async fn image_gallery(world: &mut Contract) {
    let assets = &world.catalog_detail.as_ref().expect("detail")["assets"];
    assert_eq!(assets.as_array().unwrap().len(), 1);
    assert_eq!(assets[0]["name"], "diagram.png");
    catalog_handoff("image_gallery", assets).await;
}

#[then("searching orders lists matching tables, selection opens the table and hiding the rail expands the detail pane until the menu restores its previous state")]
async fn search_menu(_: &mut Contract) {
    catalog("PASS search_menu").await;
}

#[then("a URL naming the catalog, schema and table expands the tree and selects that table in the detail pane")]
async fn flat_deep_link(_: &mut Contract) {
    catalog("PASS flat_deep_link").await;
}

#[then("collapsing hides schemas and announces the closed state, reopening shares pending discovery and retry loads failed schemas without a page reload")]
async fn disclosure(_: &mut Contract) {
    catalog("PASS disclosure").await;
    catalog("PASS pending_disclosure").await;
    catalog("PASS retry").await;
}

#[then("late detail, history and save responses preserve the new table and tab and an offline save shows the error without losing the draft")]
async fn stale_error(_: &mut Contract) {
    catalog("PASS stale_error").await;
    catalog("PASS stale_history").await;
    catalog("PASS save_navigation").await;
    catalog("PASS save_failure").await;
}

#[then("a requested partial sample, upstream and downstream tables and a notebook draft require no notebook execution")]
async fn inspect(_: &mut Contract) {
    catalog("PASS analysis").await;
}

#[then("loading the suggested contract rechecks the exact object without storing a document or rows in the notebook")]
async fn reference(_: &mut Contract) {
    catalog("PASS handoff").await;
}

#[then("the catalog shows key, classification, required, type and quality declarations separately from observations for matched, missing and unmapped properties")]
async fn rules(_: &mut Contract) {
    catalog("PASS field_rules").await;
}

#[then("the monthly count draft references only the selected view members and paid segment without execution")]
async fn semantic(_: &mut Contract) {
    catalog("PASS semantic_draft").await;
}

static SQL_ASSISTANCE_BROWSER: OnceCell<String> = OnceCell::const_new();

#[then("a delayed SQL suggestion leaves the changed target and edited cell intact without running")]
async fn completion(_: &mut Contract) {
    verify(
        &SQL_ASSISTANCE_BROWSER,
        "tests/sql-assistance-browser.py",
        "PASS Switch engines mid-completion",
    )
    .await;
}

async fn results(marker: &str) {
    static OUTPUT: OnceCell<String> = OnceCell::const_new();
    verify(&OUTPUT, "tests/result-views-browser.py", marker).await;
}

#[then("a truncated result exports 12 visible CSV rows, 50 returned JSON rows and a partial chart without another query")]
async fn partial(_: &mut Contract) {
    results("PASS Export a partial view").await;
}

#[then("only display settings and schema persist, SQL edits mark results stale and changed column types need remapping")]
async fn pinned(_: &mut Contract) {
    results("PASS Reopen a named view without storing rows").await;
}

#[then("duplicate keys require aggregation and incompatible values prevent chart downloads")]
async fn invalid(_: &mut Contract) {
    results("PASS Avoid misleading charts").await;
}

#[then("Sum draws separate bars and legend entries for NULL and the literal ∅ at the same X")]
async fn distinct_series(_: &mut Contract) {
    results("PASS Sum null and literal series separately").await;
}

#[then("CSV and JSON keep every BIGINT digit on both query paths and unsafe numeric charting is refused")]
async fn integer(_: &mut Contract) {
    results("PASS Preserve large integers on both query paths").await;
}

async fn mcp(marker: &str) {
    static OUTPUT: OnceCell<String> = OnceCell::const_new();
    verify(&OUTPUT, "tests/inbound-mcp.py", marker).await;
}

#[then("MCP discovery returns admitted metadata and excludes private history, endpoints, source and rows")]
async fn discover(_: &mut Contract) {
    mcp("PASS discovery").await;
}

#[then("only the selected cell revision and preview target are readable and expired sessions and redirects return no content")]
async fn scope(_: &mut Contract) {
    mcp("PASS scopes").await;
}

#[then("the monthly MCP draft keeps the paid segment and rejects unsupported grains and unpublished members")]
async fn month(_: &mut Contract) {
    mcp("PASS monthly").await;
}

#[then("discovery pages recheck the listing and reject foreign, stale or mismatched cursors")]
async fn paging(_: &mut Contract) {
    mcp("PASS paging").await;
}

#[then("MCP runs the approved saved SQL once and saves only the reviewed edit against its original revision")]
async fn cell_actions(_: &mut Contract) {
    mcp("PASS actions").await;
}

#[then("MCP over HTTP authenticates every POST, rejects browser origins and rechecks the Aster session")]
async fn http_access(_: &mut Contract) {
    mcp("PASS http").await;
}
