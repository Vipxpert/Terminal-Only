// /llm_harness/rust/crates/harness-tree/src/features.rs
//! Checks the feature log (docs/features.txt): each feature names the axis it varies by and gives every variant of that axis a status.

use std::collections::BTreeMap;

/// What is wrong with the feature log, one line per problem; empty when it is complete.
pub fn check_feature_log(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut axes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut features: Vec<(String, String, Vec<String>)> = Vec::new();
    for raw in text.lines().skip(1) {
        let line = raw.trim_start_matches(|c: char| c.is_whitespace() || c == '-' || ('\u{2500}'..='\u{257f}').contains(&c)).trim_end();
        if line.is_empty() || line.starts_with('/') {
            continue;
        }
        if let Some((axis, names)) = line.split_once(" = ") {
            axes.insert(axis.to_string(), names.split(',').map(|n| n.trim().to_string()).collect());
        } else if let Some((name, axis)) = line.split_once(" by ").filter(|(n, _)| !n.contains(' ')) {
            let axis = axis.split_whitespace().next().unwrap_or_default();
            features.push((name.to_string(), axis.to_string(), Vec::new()));
        } else if let Some((variant, status)) = line.split_once(": ") {
            let Some((feature, _, seen)) = features.last_mut() else {
                problems.push(format!("'{line}' belongs to no feature"));
                continue;
            };
            let (word, why) = status.split_once(' ').unwrap_or((status, ""));
            if !matches!(word, "yes" | "gap" | "unknown") {
                problems.push(format!("{feature}/{variant}: '{word}' is not yes, gap or unknown"));
            } else if word != "yes" && !(why.starts_with('(') && why.ends_with(')') && why.len() > 7) {
                problems.push(format!("{feature}/{variant}: {word} needs its reason in brackets"));
            }
            seen.push(variant.to_string());
        } else {
            problems.push(format!("cannot read '{line}'"));
        }
    }
    if features.is_empty() {
        problems.push("no feature is logged".to_string());
    }
    for (feature, axis, seen) in &features {
        let Some(variants) = axes.get(axis) else {
            problems.push(format!("{feature}: no axis '{axis}'"));
            continue;
        };
        problems.extend(variants.iter().filter(|v| !seen.contains(v)).map(|v| format!("{feature}: no status for {axis} {v}")));
        problems.extend(seen.iter().filter(|v| !variants.contains(v)).map(|v| format!("{feature}: '{v}' is not a variant of {axis}")));
        problems.extend(variants.iter().filter(|v| seen.iter().filter(|s| s == v).count() > 1).map(|v| format!("{feature}: {v} is listed twice")));
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(rel: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).unwrap();
        std::fs::read_to_string(root.join(rel)).unwrap()
    }

    #[test]
    fn the_projects_feature_log_is_complete() {
        let text = repo("docs/features.txt");
        assert_eq!(check_feature_log(&text), Vec::<String>::new());
        let hosts = text.lines().find_map(|l| l.split_once("host = ")).unwrap().1.to_string();
        let caps = repo("adapters/capabilities.json");
        let listed: Vec<&str> = caps.lines().filter_map(|l| l.strip_prefix("  \"")?.strip_suffix("\": {")).collect();
        assert!(listed.len() >= 4, "{listed:?}");
        for host in listed {
            assert!(hosts.split(", ").any(|h| h == host), "adapters/capabilities.json has {host}: add it to the host axis");
        }
    }

    #[test]
    fn missing_variants_and_unexplained_gaps_are_named() {
        let bad = "# x\n/axes\n os = a, b, c\n f by os (x)\n  a: gap\n  b: maybe\n g by moon\n";
        let p = check_feature_log(bad).join("\n");
        for want in ["f/a: gap needs its reason", "'maybe' is not", "f: no status for os c", "g: no axis 'moon'"] {
            assert!(p.contains(want), "{want} in {p}");
        }
    }
}
