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

fn collect_features(dir: &Path, recursive: bool, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        if kind.is_dir() {
            if !recursive
                || entry.file_name() == ".terraform"
                || path.ends_with("charts/aster/charts")
            {
                continue;
            }
            collect_features(&path, true, files);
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
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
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
    collect_features(&root, false, &mut files);
    for dir in [
        "docker",
        "tests/e2e",
        "features",
        "crates",
        "charts/aster",
        "terraform/access-policy",
    ] {
        let source = root.join(dir);
        if !source.try_exists().unwrap()
            && matches!(dir, "features" | "charts/aster" | "terraform/access-policy")
        {
            continue;
        }
        assert_eq!(source.canonicalize().unwrap(), source, "symlink in {dir}");
        collect_features(&source, true, &mut files);
    }
    let mut legacy: BTreeSet<_> = include_str!("../../../tests/bdd-legacy-placements.txt")
        .lines()
        .collect();
    let mut contracts = Vec::new();
    let mut repository_tests = BTreeMap::new();
    let mut tooling_tests = BTreeMap::new();
    let mut e2e_tests = BTreeMap::new();
    let mut fixture_tests = BTreeMap::new();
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
        let deployment = path.starts_with("charts/") || path.starts_with("terraform/");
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
                assert!(
                    [tagged("tooling"), tagged("fixture"), tagged("e2e")]
                        .into_iter()
                        .filter(|v| *v)
                        .count()
                        <= 1,
                    "{path}: choose one runner"
                );
                let (tests, lane) = if tagged("tooling") {
                    (&mut repository_tests, "repository-bound")
                } else if tagged("e2e") {
                    (&mut e2e_tests, "e2e-bound")
                } else if tagged("fixture") {
                    (&mut fixture_tests, "fixture-bound")
                } else if deployment {
                    (&mut tooling_tests, "tooling-bound")
                } else {
                    (&mut rust_tests, "rust-bound")
                };
                for scenario in &feature.scenarios {
                    let names: Vec<_> = scenario
                        .tags
                        .iter()
                        .filter_map(|tag| tag.strip_prefix("test-"))
                        .collect();
                    let [test] = names.as_slice() else {
                        panic!("{path}: expected one @test- binding")
                    };
                    if tagged("e2e") {
                        assert!(
                            matches!(
                                test.split_once('_'),
                                Some(("compute" | "catalog" | "benchmark" | "starrocks", _))
                            ),
                            "{path}: name a suite run by bdd-complete"
                        );
                    }
                    assert!(
                        !test.is_empty()
                            && test
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_'))
                    );
                    assert!(
                        tests
                            .insert(test.to_string(), scenario.name.clone())
                            .is_none(),
                        "duplicate binding {test}"
                    );
                }
                lane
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
        if lane != "journey" {
            if legacy.remove(path.as_str()) {
                assert!(
                    !feature.tags.iter().any(|t| t.starts_with("capability-")),
                    "{path}: remove its legacy placement exception"
                );
            } else {
                assert!(
                    bound || native,
                    "{path}: new contracts cannot enter the backlog"
                );
                contracts.push((path.clone(), feature.tags));
            }
        }
        *totals.entry(lane).or_insert(0) += count;
        rows.push((flows, lane, owner.to_owned(), name, path, count));
    }
    assert!(
        backlog.is_empty(),
        "stale backlog entries: {:?}",
        backlog.keys()
    );
    assert!(legacy.is_empty(), "stale placement exceptions: {legacy:?}");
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
    let mut index = String::from(
        "# Aster behavior index\n\nGenerated by `just bdd-map`. See [architecture and test lanes](bdd.md). Counts include each outline row once. These are bindings and gaps, not test results.\n\n| Lane | Cases |\n|---|---:|\n",
    );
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
    index.push_str("\n## Contract placement\n\n");
    for placement in placements(&root, &contracts, &journeys).unwrap() {
        writeln!(index, "{placement}").unwrap();
    }
    index.push_str("\n## Required native tests\n\n");
    for (test, scenario) in rust_tests {
        writeln!(index, "- Rust test `{test}` for {scenario}").unwrap();
    }
    for (test, scenario) in e2e_tests {
        writeln!(index, "- E2E test `{test}` for {scenario}").unwrap();
    }
    for (test, scenario) in fixture_tests {
        writeln!(index, "- Fixture test `{test}` for {scenario}").unwrap();
    }
    for (test, scenario) in repository_tests {
        writeln!(index, "- Repository test `{test}` for {scenario}").unwrap();
    }
    for (test, scenario) in tooling_tests {
        writeln!(index, "- Tooling test `{test}` for {scenario}").unwrap();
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

fn placements(
    root: &Path,
    contracts: &[(String, Vec<String>)],
    journeys: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let mut groups = BTreeMap::new();
    let mut rows = Vec::new();
    for (path, tags) in contracts {
        let mut capability = None;
        let mut definition = None;
        let mut flows = BTreeSet::new();
        for tag in tags {
            let (key, value) = tag.split_once('-').unwrap_or((tag, ""));
            match key {
                "flow" if journeys.contains(value) && flows.insert(value) => (),
                "capability"
                    if capability.is_none()
                        && value.split('-').all(|part| {
                            !part.is_empty()
                                && part
                                    .bytes()
                                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                        }) =>
                {
                    capability = Some(value)
                }
                "component" | "module" | "implementation" if definition.is_none() => {
                    definition = Some((key, value))
                }
                "flow" | "capability" | "component" | "module" | "implementation" | "level" => {
                    return Err(format!("{path}: invalid or duplicate @{tag}"));
                }
                _ if value.contains('.') => {
                    return Err(format!("{path}: unsupported definition @{tag}"));
                }
                _ => (),
            }
        }
        let (Some(group), Some((level, file))) = (capability, definition) else {
            return Err(format!("{path}: set one capability and one definition"));
        };
        if flows.is_empty()
            || file.is_empty()
            || file.starts_with('.')
            || file.to_ascii_lowercase().ends_with(".feature")
            || !file
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
        {
            return Err(format!(
                "{path}: expected a journey and adjacent definition"
            ));
        }
        let source = Path::new(path).with_file_name(file);
        if !root
            .join(&source)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file())
        {
            return Err(format!("{path}: missing regular definition {file}"));
        }
        let (expected, levels) = groups
            .entry(group)
            .or_insert_with(|| (flows.clone(), BTreeSet::new()));
        if *expected != flows {
            return Err(format!("{path}: disconnected journeys for {group}"));
        }
        levels.insert(level);
        rows.push(format!(
            "- {group} [{level}](../{}) — `{path}`",
            source.display()
        ));
    }
    for (group, (_, levels)) in groups {
        if !levels.contains("module")
            || (levels.contains("component") && !levels.contains("implementation"))
        {
            return Err(format!(
                "{group}: need a module and all three levels for a component"
            ));
        }
    }
    rows.sort();
    Ok(rows)
}

fn check_example(examples: &[&str]) -> Result<Vec<String>, String> {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("lib.rs"), "").unwrap();
    fs::write(dir.path().join("RULE.FEATURE"), "").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("lib.rs", dir.path().join("alias.rs")).unwrap();
    let contracts: Vec<_> = examples
        .iter()
        .enumerate()
        .map(|(i, tags)| {
            (
                format!("case-{i}.feature"),
                tags.split_whitespace().map(String::from).collect(),
            )
        })
        .collect();
    placements(
        dir.path(),
        &contracts,
        &BTreeSet::from(["service".to_owned(), "compute".to_owned()]),
    )
}

const MODULE: &str = "flow-service capability-access module-lib.rs";
const COMPONENT: &str = "flow-service capability-access component-lib.rs";
const IMPLEMENTATION: &str = "flow-service capability-access implementation-lib.rs";

#[test]
fn contract_owner() {
    check_example(&[MODULE]).unwrap();
    for tags in [
        "",
        "module-missing.rs",
        "module-../lib.rs",
        "module-alias.rs",
        "module-RULE.FEATURE",
        "module-lib.rs module-lib.rs",
        "module-lib.rs implementation-lib.rs",
        "module-lib.rs capability-other",
        "level-module",
        "module-lib.rs interface-other.rs",
        "module-lib.rs level-unsupported",
    ] {
        assert!(
            check_example(&[&format!("flow-service capability-access {tags}")]).is_err(),
            "accepted {tags}"
        );
    }
    assert!(check_example(&["flow-service module-lib.rs"]).is_err());
    assert!(check_example(&["flow-service capability--- module-lib.rs"]).is_err());
    assert!(check_example(&["flow-service capability-a--b module-lib.rs"]).is_err());
}

#[test]
fn contract_levels() {
    check_example(&[MODULE]).unwrap();
    check_example(&[COMPONENT, MODULE, IMPLEMENTATION]).unwrap();
    assert!(check_example(&[COMPONENT, MODULE]).is_err());
    assert!(check_example(&[IMPLEMENTATION]).is_err());
}

#[test]
fn contract_flow() {
    check_example(&[COMPONENT, MODULE, IMPLEMENTATION]).unwrap();
    assert!(check_example(&["flow-unknown capability-access module-lib.rs"]).is_err());
    assert!(check_example(&[
        COMPONENT,
        "flow-compute capability-access module-lib.rs",
        IMPLEMENTATION
    ])
    .is_err());
}
