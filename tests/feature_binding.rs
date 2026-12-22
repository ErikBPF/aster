//! The inventory and both Cucumber runners must select the same contracts.

pub fn executable(feature: &cucumber::gherkin::Feature) -> bool {
    let tagged = |tag: &str| feature.tags.iter().any(|value| value == tag);
    tagged("contract") && !tagged("unautomated") && !tagged("native")
}
