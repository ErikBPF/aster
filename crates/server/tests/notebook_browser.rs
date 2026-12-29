#[path = "support/browser_report.rs"]
mod browser_report;
const BROWSER_SCRIPT: &str = "tests/legacy-engine-browser.py";

macro_rules! browser_case {
    ($name:ident) => {
        #[test]
        fn $name() {
            browser_report::check(&[stringify!($name)]);
        }
    };
}

browser_case!(idle_edit_autosaves);
browser_case!(legacy_engine_autosave);
browser_case!(notebook_markdown_preview);
browser_case!(notebook_attach_exchange);
browser_case!(notebook_compute_selector);
browser_case!(notebook_compute_scope);
browser_case!(notebook_choose_mixed_context);
browser_case!(notebook_manage_models);
browser_case!(notebook_markdown_to_sql);
browser_case!(notebook_recover_operations);
browser_case!(notebook_command_search);
browser_case!(notebook_selection_actions);
browser_case!(notebook_deleted_selection);
