//! Keep the user journeys, module contracts and migration backlog in sync.
//! Execution belongs to the unfiltered Cucumber binaries, not this inventory.
use cucumber::gherkin::{Feature, StepType};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "../../../tests/feature_binding.rs"]
mod feature_binding;

fn collect_features(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        if kind.is_dir() {
            collect_features(&path, files);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("feature"))
        {
            assert!(kind.is_file(), "expected a regular file: {path:?}");
            files.push(path);
        }
    }
}

fn cases(feature: &Feature, path: &str, bound: bool) -> usize {
    let mut count = 0;
    let mut titles = BTreeSet::new();
    for scenario in feature
        .scenarios
        .iter()
        .chain(feature.rules.iter().flat_map(|r| &r.scenarios))
    {
        assert!(
            titles.insert(scenario.name.trim()),
            "{path}: duplicate scenario {}",
            scenario.name
        );
        if bound {
            assert!(
                scenario.steps.iter().any(|s| s.ty == StepType::Then),
                "{path}: {} needs an outcome",
                scenario.name
            );
        }
        if scenario.examples.is_empty() {
            assert!(
                !scenario.keyword.contains("Outline"),
                "{path}: missing examples"
            );
            count += 1;
        } else {
            for example in &scenario.examples {
                let rows = example.table.as_ref().map_or(0, |t| t.rows.len());
                assert!(rows > 1, "{path}: empty examples");
                count += rows - 1;
            }
        }
    }
    assert!(count > 0, "{path}: empty feature");
    count
}

#[test]
#[should_panic(expected = "duplicate scenario")]
fn duplicate_scenario_titles() {
    let feature = Feature::parse(
        "Feature: Example
          Scenario: Same name
            Then ok
          Rule: Another boundary
            Scenario: Same name
              Then ok",
        Default::default(),
    )
    .unwrap();
    cases(&feature, "example.feature", true);
}

#[test]
fn behavior_map() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut backlog = BTreeMap::new();
    for line in include_str!("../../../tests/bdd-backlog.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [flow, lane, path, hash] = fields[..] else {
            panic!("invalid backlog entry {line}")
        };
        assert!(matches!(
            lane,
            "draft" | "rust" | "tooling" | "postgres" | "live"
        ));
        assert!(
            backlog.insert(path, (flow, lane, hash)).is_none(),
            "duplicate {path}"
        );
    }

    let mut files = Vec::new();
    collect_features(&root.join("features"), &mut files);
    collect_features(&root.join("crates"), &mut files);
    let mut names = BTreeSet::new();
    let mut journeys = BTreeSet::new();
    let mut details = BTreeSet::new();
    let mut rust_tests = BTreeMap::new();
    let mut rows = Vec::new();
    let mut totals = BTreeMap::new();
    for file in files {
        let path = file
            .strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let owner = if let Some(relative) = path.strip_prefix("crates/") {
            let (owner, _) = relative.split_once('/').expect("missing crate name");
            assert!(
                root.join("crates").join(owner).join("Cargo.toml").is_file(),
                "{path}: unknown crate"
            );
            owner
        } else {
            "repo"
        };
        let name = file.file_name().unwrap().to_str().unwrap().to_owned();
        let feature = Feature::parse_path(&file, Default::default())
            .unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            names.insert((owner.to_owned(), feature.name.clone())),
            "{path}: duplicate feature in {owner}"
        );
        let tagged = |tag| feature.tags.iter().any(|t| t == tag);
        let bound = matches!(owner, "server" | "core") && feature_binding::executable(&feature);
        let native = tagged("native") && tagged("contract") && !backlog.contains_key(path.as_str());
        let count = cases(&feature, &path, bound || native);
        let (flows, lane) = if bound || native {
            let flows: Vec<_> = feature
                .tags
                .iter()
                .filter_map(|t| t.strip_prefix("flow-"))
                .collect();
            assert!(
                !flows.is_empty(),
                "{path}: link a journey with @flow-<name>"
            );
            let lane = if native {
                assert!(!tagged("unautomated") && !tagged("journey"));
                assert_eq!(
                    feature.scenarios.len(),
                    count,
                    "{path}: bind each case separately"
                );
                if path == "crates/controller/src/metadata-bootstrap.feature" {
                    assert_eq!(count, 1);
                    assert_eq!(
                        feature.scenarios[0].name,
                        "Both writers wait for the same schema transaction"
                    );
                    "postgres"
                } else {
                    for scenario in &feature.scenarios {
                        let names: Vec<_> = scenario
                            .tags
                            .iter()
                            .filter_map(|tag| tag.strip_prefix("test-"))
                            .collect();
                        let [test] = names.as_slice() else {
                            panic!("{path}: expected one @test- binding")
                        };
                        assert!(
                            !test.is_empty()
                                && test
                                    .chars()
                                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_'))
                        );
                        assert!(
                            rust_tests
                                .insert(test.to_string(), scenario.name.clone())
                                .is_none(),
                            "duplicate binding {test}"
                        );
                    }
                    "rust-bound"
                }
            } else if tagged("journey") {
                assert_eq!(owner, "server");
                assert_eq!(flows.len(), 1);
                assert!(
                    journeys.insert(flows[0].to_owned()),
                    "{path}: duplicate journey"
                );
                "journey"
            } else {
                for flow in &flows {
                    details.insert((flow.to_string(), owner.to_string()));
                }
                "module"
            };
            (flows.join(", "), lane)
        } else {
            let (flow, lane, digest) = backlog.remove(path.as_str()).unwrap_or_else(|| {
                panic!("{path}: no executable binding. Add a module runner and a journey")
            });
            let hash = format!("{:x}", Sha256::digest(fs::read(&file).unwrap()));
            assert_eq!(
                hash, digest,
                "{path}: bind the changed feature and remove its backlog entry"
            );
            (flow.to_owned(), lane)
        };
        *totals.entry(lane).or_insert(0) += count;
        rows.push((flows, lane, owner.to_owned(), name, path, count));
    }
    assert!(
        backlog.is_empty(),
        "stale backlog entries: {:?}",
        backlog.keys()
    );
    assert!(!journeys.is_empty());
    for flow in &journeys {
        for owner in ["core", "server"] {
            assert!(
                details.contains(&(flow.clone(), owner.to_owned())),
                "{flow}: missing {owner} detail"
            );
        }
    }
    rows.sort();
    let mut index = String::from("# Aster behavior index\n\nGenerated by `just bdd-map`. See [architecture and test lanes](bdd.md). Counts include each outline row once. These are bindings and gaps, not test results.\n\n| Lane | Cases |\n|---|---:|\n");
    for (lane, count) in totals {
        writeln!(index, "| {lane} | {count} |").unwrap();
    }
    index.push_str("\n| Journey | Lane | Owner | Feature | Cases |\n|---|---|---|---|---:|\n");
    for (flows, lane, owner, name, path, count) in rows {
        for flow in flows.split(", ") {
            assert!(journeys.contains(flow), "{path}: no journey for {flow}");
        }
        writeln!(
            index,
            "| {flows} | {lane} | {owner} | [{name}](../{path}) | {count} |"
        )
        .unwrap();
    }
    index.push_str("\n## Required native tests\n\n");
    for (test, scenario) in rust_tests {
        writeln!(index, "- Rust test `{test}` for {scenario}").unwrap();
    }
    let dest = root.join("docs/behavior-index.md");
    if std::env::var_os("ASTER_WRITE_BDD_INDEX").is_some() {
        fs::write(&dest, &index).unwrap();
    }
    assert!(
        fs::read_to_string(dest).is_ok_and(|s| s == index),
        "stale behavior index. Run just bdd-map"
    );
}
