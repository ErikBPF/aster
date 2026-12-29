# Notebooks and Git

**Implemented:** A notebook is a diff-friendly `.aster` text file with cells
and SQL. `ASTER_NOTEBOOK_DIR` names a local Git checkout; Aster initializes one
if needed. `ASTER_NOTEBOOK_BRANCH` chooses one process-configured branch
(`session` by default). A successful save commits only the notebook path when
there is a change and returns the checkout's HEAD revision. Repeating an
unchanged save returns HEAD without a new commit. `GetNotebook` and listing
read the committed tree; uncommitted external edits are not notebook state.
Git hooks are disabled for this store's commands.

The production legacy branch is not created separately for each signed-in user
or browser session. It does not fetch or push a remote. Creating a notebook
requires an explicit absence precondition; updating one requires the content
revision of the committed notebook blob. A stale revision returns a conflict
without replacing newer content. New content is assigned to its creator in
the metadata store. An administrator must assign an exact owner to older
unassigned content before anyone can edit it; corrections require the current
owner, content revision and a reason. Back up both the checkout's Git
administrative data, including `aster.source`, and the metadata database's
owner records. A response commit revision is local history; the content revision is
for stale-write checks. Neither proves GitHub synchronization. IDs accept only
ASCII letters, digits, `_` and `-`, up to 64 characters. The server checks
identity and editor permission before a save.

For a legacy notebook, an administrator reads its current content revision,
then calls `PUT /api/admin/notebooks/{id}/owner` with `owner` (the exact
authenticated subject) and `expected_content_revision`. To correct an existing
assignment, include `expected_owner` and a nonempty `reason`. A content or
owner mismatch returns a conflict; unassigned material stays readable but
read-only until assignment succeeds.

Use the notebook page's **Save** action or the `SaveNotebook` RPC; browser edits
also autosave after a short idle and leave the tab with a warning if a save is
still pending. A saved
notebook can be reopened through `GetNotebook`; from the checkout, `git log`
and `git show <revision>` inspect older committed content. The v2 text format
escapes SQL lines that resemble cell markers or begin with a backslash; the
reader still accepts v1 files. Notebook-level Data context uses v3 with a JSON
`# context:` header containing `catalog_context` and `schema`. REST and RPC edits
that omit context preserve the saved pair; an explicit empty object clears it.
Notebook queries inherit that pair and refuse conflicting request values.
Uniform legacy SQL-cell contexts seed the selector; mixed contexts require an
explicit choice and retain cell metadata until then. Older binaries cannot read
v3 files, so rolling back requires restoring compatible notebook revisions too. The optional `# engine: <id>` header makes one
engine authoritative for the notebook; runs that name another engine are
refused. Legacy per-cell `engine=` markers still parse when the header is
absent. Back up the repository before replacing its volume or enabling v2
writes; an older Aster version cannot read v2 files. See
[operations](operations.md).

A cell's first non-empty line selects its kind: `%md` renders sanitized
Markdown (including Mermaid fenced blocks) and never executes; `%sql` is
accepted for symmetry and is stripped; anything else is SQL. The browser shows
edit and preview modes for Markdown, a `+ Cell` control between cells and
a persistent `+ Cell` below the list. Move arrows stay visible in cell headers. Typing `%md` changes the cell kind; there is no
separate Markdown creation button.

In the browser, `Ctrl/⌘+Enter` runs the focused cell, `Shift+Enter` runs it
and advances, and `Ctrl/⌘+S` saves the notebook. The toolbar also offers
**Run all**. Running SQL is separate from committing notebook text.

**Verified:** [`notebooks.feature`](../crates/server/features/notebooks.feature)
runs against a temporary real Git repository through the server Cucumber
runner. [`notebook-format.feature`](../crates/core/features/notebook-format.feature)
checks serialization. `just notebook-validation` also exercises local Git
transaction regressions. `just notebook-ownership-validation` runs 13 owner
tests, six bound ownership scenarios and a disposable PostgreSQL owner/audit
reconnect check. The Git store also refuses a second process opening the same
checkout while the first holds its lock. These checks do not prove remote sync,
personal branch isolation or the lock's behavior on Build-host's volume.

`just notebook-isolation-validation` also passes a disposable local fixture
for two teams, isolated session branches, versioned maintainer target changes,
pinned default ancestry and owner-only read-only recovery of an expired
session's content. A branch key is derived from the session ID without putting
the bearer ID in a Git ref or checkout path. This fixture is not activated by
the production `build_state`: client route parity and a live GitHub App
installation remain rollout gates.

The team target configuration route has a separate default-off PostgreSQL/App
path. A manual server deployment may set `ASTER_TEAM_GIT_ENABLED=1` with a
PostgreSQL `DATABASE_URL`, `ASTER_OIDC_ISSUER` and signed
`ASTER_IDP_USER_UUID_CLAIM`,
`ASTER_AUTHENTIK_API_ORIGIN`, and the dedicated
`ASTER_AUTHENTIK_READ_TOKEN` secret. Set `ASTER_TEAM_GIT_POLICY_FILE` to a
server-owned JSON file mapping each team to exact member/maintainer group
UUIDs, one numeric GitHub App installation ID, and allowed repository names
with numeric IDs. Set `ASTER_GITHUB_APP_ID` and
`ASTER_GITHUB_APP_KEY_NAME` naming the App private
key in the configured SecretStore. A missing or invalid dependency fails
startup. The chart has no team Git policy mount or App secret wiring yet, so
this is a manual test path, not an Build-host deployment recipe.

The policy file uses these exact fields; replace every illustrative identifier
with the team's verified values:

```json
{
  "alpha": {
    "member_group_uuid": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
    "maintainer_group_uuid": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
    "installation_id": 41,
    "allowed_repositories": { "example/team-notebooks": 73 }
  }
}
```

A freshly verified team maintainer uses
`PUT /api/teams/{team}/notebook-target` with `repository` and
`default_branch`, plus `If-None-Match: *` on creation or the quoted current
version in `If-Match` on correction. The server checks current group UUIDs,
the team allowlist, numeric installation/repository identity and exact
default ref before the PostgreSQL version/audit transaction. A current team
member may read the target with `GET` on the same path. The response reports
`active: false`: configuration does not start a workspace, clone, or GitHub
Sync. `just notebook-team-target-validation` proves this route with a fake
App and disposable PostgreSQL, including two-team denial, stale version,
identity removal, restart and audit checks. It does not prove a live GitHub
installation or safe workspace activation.

The local team-workspace fixture exposes team-qualified conversation and
helper-choice REST and Connect routes. Connect adds optional team and
`session`/`personal` workspace selectors; the server derives the branch from
the authenticated session and verifies that the notebook exists there before
reading state or sending a chat turn. A repeated notebook ID does not share a
transcript or helper choice across teams or sessions. Unqualified Connect chat
and helper requests refuse in team mode; the single-checkout wire behavior
remains available when team mode is off. `just notebook-isolation-validation`
covers same-workspace REST/Connect reads, one scoped chat turn and denied turns
that never reach the helper. The opt-in local team page routes Save, explicit
Sync, helper choice and chat through this context; `just
team-browser-validation` checks its browser requests with mocked transport
and a team page route test. Production workspace activation, current editor
write permission, team notebook list/TUI parity and live GitHub proof remain
unfinished.

`just notebook-sync-validation` exercises the opt-in team route against a
disposable local bare repository. `POST /api/teams/{team}/notebooks/{id}/sync`
pushes only the authenticated caller's server-derived personal or session
branch. It verifies the exact remote ref and commit before reporting `synced`.
The route rejects client-selected repositories or refs; a failed push retains
the local commit. A ref lease prevents concurrent remote creation or deletion
from being overwritten, and an acknowledged sync record prevents later remote
deletion from silently recreating the branch. A durable pre-push intent is
bound to the destination, ref and local commit. After a lost acknowledgement,
a retry reconciles it only if that exact remote ref still has the intended
commit; a deleted or changed ref requires explicit recovery. A failed attempt
with no remote update can also leave an intent requiring operator recovery.
This local fixture is not enabled by production `build_state` and does not
prove a live GitHub installation or complete Sync status UI.

[Team Sync](../crates/server/src/team-notebook-sync.feature) uses the
team's configured repository and default branch. A designated maintainer
with verified team membership can change that target. Aster rejects
[duplicate numeric repository IDs](../crates/server/src/team-repository-identity.feature)
because branch names lack a team prefix. Personal and session branches
start from the team default. GitHub repository readers may inspect them.
Promotion requires a separate pull request.

**When the remote advances**, [Team Sync](../crates/server/src/notebook-remote-sync.feature)
reports a conflict and preserves the checkout, even when clean. Sync is push-only.
In recoverable workspaces, use [Pull](../crates/core/src/workspace-checkout.feature)
to fast-forward a clean checkout. Commit drafts first. Divergent histories
require external resolution.

[Notebook checks](bdd.md#notebook-boundaries) exercise target verification,
push recovery and credentials in separate fixtures. Production activation,
conflict UX and validation against a named disposable GitHub installation
remain open. Before migration, an administrator must assign an owner to
each legacy notebook. Unassigned notebooks must stay read-only.

## Recoverable web workspaces (opt-in)

With `ASTER_WORKSPACES_ENABLED=1`, `/workspaces` replaces the legacy notebook
entry point. Each owner can create up to ten workspaces, each containing up to
eight approved repository checkouts. One active branch belongs to each checkout;
its notebooks share that branch. Initial clones use shallow history with bounded
deepening to the registered base commit. Repository approval remains a maintainer
operation through `ConfigureWorkspaceRepository` and the scoped GitHub App.

Autosave stores a draft without committing. “Saved draft” acknowledges both the
immutable object and its PostgreSQL pointer. Commit records the selected notebook;
Push publishes committed changes. Pull only fast-forwards a clean checkout.
Branch switching requires committed drafts. Open PR verifies the current commit
is published and returns the exact repository/head/base request, reusing an
existing matching request. The notebook shows its repository, branch and commit.
Publication, branch and recovery controls are grouped under the collapsed
**Git & branch** panel. The header shows the readable branch suffix; the panel
retains its full Git ref. Notebook-level Data and Compute selections are saved
with drafts and govern execution, with legacy per-cell fallback when absent.

A second browser opens read-only. Take over editing rotates the writer capability
and rejects stale writes. A remote operation with an uncertain outcome blocks
mutation and takeover. Check remote operation verifies an uncertain Push against
the exact intended commit or looks up an uncertain PR without creating another.
It does not clear an operation that may still be running. See the recovery
procedure in [operations](operations.md).

Workspace recovery includes Git objects, refs, index, shallow metadata, local
commits, working files, and open notebook tabs. It excludes executable Git
configuration, hooks, credentials, query results, running queries and assistant
conversations. Workspace query execution uses the saved, admitted cell and its
checkout version. Assistant controls are unavailable in this delivery. The first
delivery accepts regular files and directories; symlinks, external Git object
stores and special files are rejected instead of silently omitted. A checkout
has a 64 MiB working-tree content limit and a 10,000-entry limit; Git objects,
refs and index are limited separately at 64 MiB, so the 128 MiB clone staging
budget is content plus Git metadata. A repository that exceeds either limit is
refused with the limit named, after the shallow transfer. The dashboard shows quota
usage. Incomplete deletion remains visible and charged until cleanup succeeds.

Existing legacy files are not reassigned or moved automatically. An explicitly
owned legacy notebook can be copied as a new draft with
`ImportWorkspaceNotebook`: provide the destination workspace/checkout, current
writer capability and checkout version, notebook ID, and exact legacy content
revision. The ownership record and current legacy blob must agree. Unassigned,
other-owner, stale or existing destination notebooks are refused. Obtain the
legacy revision before enabling workspace mode; retain the original checkout and
ownership records for rollback. Import never creates a commit or remote write.

Export checkout downloads a portable tar archive of the last durable Git history
and files, including unpublished commits and drafts. Extract it into a new empty
directory, inspect `git status` and `git log`, then resolve divergence using your
own Git credentials. The export contains no Aster transport credentials or
executable repository hooks. It does not upload an externally resolved checkout
back into Aster; publish the resolved branch externally and use fast-forward Pull
when its history contains the local head. An uncertain remote operation stays
read-only until its exact outcome is resolved.


### Notebook commands and recovery

Notebook overflow exposes Find action (Ctrl/Cmd+Shift+P), outline, source search and revision history. The Shortcuts button explains keyboard navigation. Cell
checkboxes select multiple cells; Shift-click selects a range. Visible arrows
still move one cell. Commands duplicate, move, delete or run the selected cells
in document order. Copies receive new identities and do not copy assistant
sessions. Split preserves Markdown markers; merge refuses incompatible kinds,
metadata or legacy engines.

Undo/redo retains the latest 50 cell operations in the current page. Native text
editor undo remains separate. Reloading clears operation history; Git revision
history remains available. Undo refuses to overwrite text edited after an
operation, and it waits for running cells. Deleting all cells is refused.

The outline navigates Markdown headings, excluding fenced code. Find and replace
searches literal cell source, either throughout the notebook or within the
selection. Apply requires a current preview; replacement is one undoable action.

Results support bounded scrolling, collapse and CSV download of displayed rows.
Truncated exports are named accordingly. CSV quotes fields, leaves null values
empty, and prefixes formula-shaped strings with an apostrophe for spreadsheet
safety. Clearing output removes browser results and future visible-output
attachments, not stored exchanges.

Revision history lists the latest 50 notebook-changing commits in the authorized
workspace branch. The preview compares complete notebook source and metadata.
Restore reads the selected revision on the server and writes it using the
previewed current content revision. Concurrent edits cause a conflict; restore
never retries with a refreshed precondition. Historical legacy context is
preserved exactly. An unchanged restoration does not create a redundant commit.
Team restores remain local until the existing explicit Sync action.


### Cell navigation and selection

Escape leaves the SQL editor and focuses its cell; Enter edits the active cell.
Autocomplete consumes Escape first, and dialogs close without activating cell
shortcuts. The mode hint distinguishes editing from cell navigation. Checkboxes
and Shift-click select cells; a contextual toolbar shows the count and exposes
Run selected, movement, duplication, deletion and clear selection. Per-cell
buttons still act on their own cell.

With a cell or its checkbox focused, arrows select adjacent cells and Shift plus
arrows extends or shrinks the range. Ctrl/Cmd+Shift+Up/Down moves the selection.
Ctrl/Cmd+Enter runs selected SQL cells through the shared queue. Shift+Enter runs
and advances beyond the range only if focus and selection have not changed while
waiting. A/B inserts SQL above/below; Z/Shift+Z undoes/redoes a cell operation; ?
opens help. Text fields and assistant inputs retain normal typing and their
existing shortcuts. Repeated mutation keys are ignored. Markdown remains `%md`;
there are no Y/M type shortcuts.

## Ask about a catalog table

Choose **Ask about this table** on a table with an authorized SQL draft.
Review the engine and query, then create a personal notebook. The notebook
stores the query. The assistant opens with an editable question based on
the saved revision, without running SQL, attaching sample rows or contacting
the model. Review the engine and SQL in the question before pressing **Send**.
If you change the notebook first, edit the question to reflect those changes.
Reopening the notebook normally does not recreate the question.

## Result views

Run a SQL cell, then choose Table, Line, Bar or Scatter. Filter returned
rows, sort and select visible columns. Pick axes and optionally a series
for charts. Use an explicit sum for repeated category keys. A view supports
up to eight series. Pin a named view to keep one configuration per cell.
Save the notebook and rerun to restore it. Changed column names or types
require remapping. Local filters and row values stay out of the view settings.

CSV downloads the visible table. JSON includes all returned rows, even hidden
columns and filtered rows. PNG captures the chart. A truncated result covers
only the returned sample. Downloads are local copies of already displayed
data and cannot be recalled. These actions never repeat the query or create
a database table. Run `just result-views-browser` for the browser checks.

Integers outside JavaScript's safe range are preserved as text in the
table and downloads. Browsers unable to recover the original digits ask
for an explicit text cast. Use a smaller numeric scale for chart axes.
