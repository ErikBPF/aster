//! Browser and stdio suites exercise several outcomes in one process. Match the
//! individual success line so a filtered or skipped case cannot pass silently.
use super::Contract;
use cucumber::then;
use tokio::sync::OnceCell;

async fn verify(output: &OnceCell<String>, script: &str, marker: &str) {
    let lines = output
        .get_or_init(|| async {
            let result = tokio::process::Command::new("python3")
                .arg(script)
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
        })
        .await;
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

async fn catalog(marker: &str) {
    static OUTPUT: OnceCell<String> = OnceCell::const_new();
    verify(&OUTPUT, "tests/catalog-navigation-browser.py", marker).await;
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
