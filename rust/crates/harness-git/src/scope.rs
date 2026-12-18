// /llm_harness/rust/crates/harness-git/src/scope.rs
//! 3-primitive role kernel (`worker`, `advisor`, `leader`) and mutually exclusive
//! per-session write-scope ownership (`.git/llm_harness/sessions.json`).

use harness_core::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeClaim {
    pub aim: String,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub aim: String,
    #[serde(default = "default_roles")]
    pub roles: Vec<String>,
    #[serde(default)]
    pub lens: Option<String>,
    #[serde(default)]
    pub worker_limit: Option<Vec<String>>,
    #[serde(default)]
    pub scope: Option<ScopeClaim>,
}

fn default_roles() -> Vec<String> {
    vec!["worker".to_string(), "advisor".to_string()]
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRegistry {
    pub sessions: BTreeMap<String, SessionRecord>,
}

fn norm_path(p: &str) -> String {
    p.trim().trim_start_matches('/').replace('\\', "/")
}

impl SessionRegistry {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize sessions failed: {e}"))?;
        write_atomic(path, json.as_bytes())
    }

    /// Claim write scope for `session`, refusing paths held by another session or outside `worker_limit`.
    /// Preemptive ownership of not-yet-existing paths is allowed.
    pub fn claim_scope(
        &mut self,
        session: &str,
        aim: &str,
        paths: &[String],
    ) -> Result<Vec<String>, String> {
        let norm: Vec<String> = paths
            .iter()
            .map(|p| norm_path(p))
            .filter(|p| !p.is_empty())
            .collect();

        if let Some(rec) = self.sessions.get(session) {
            if !rec.roles.iter().any(|r| r == "worker") {
                return Err(format!(
                    "session '{session}' lacks the 'worker' role primitive and cannot claim write scope"
                ));
            }
            if let Some(ref limits) = rec.worker_limit {
                for p in &norm {
                    if !limits.iter().any(|pref| p.starts_with(pref)) {
                        return Err(format!(
                            "path '/{p}' is outside session '{session}' worker_limit ({})",
                            limits.join(", ")
                        ));
                    }
                }
            }
        }

        for (other, rec) in &self.sessions {
            if other == session {
                continue;
            }
            if let Some(ref sc) = rec.scope {
                for p in &norm {
                    if sc.paths.iter().any(|held| held == p) {
                        return Err(format!(
                            "path '/{p}' is already held by session '{other}'"
                        ));
                    }
                }
            }
        }

        let entry = self
            .sessions
            .entry(session.to_string())
            .or_insert_with(|| SessionRecord {
                aim: aim.to_string(),
                roles: default_roles(),
                lens: None,
                worker_limit: None,
                scope: None,
            });
        entry.scope = Some(ScopeClaim {
            aim: aim.to_string(),
            paths: norm.clone(),
        });
        Ok(norm)
    }

    pub fn release_scope(&mut self, session: &str) {
        if let Some(rec) = self.sessions.get_mut(session) {
            rec.scope = None;
        }
    }

    /// Check whether `session` owns `rel_path` in its current write scope.
    pub fn owns_path(&self, session: &str, rel_path: &str) -> bool {
        let target = norm_path(rel_path);
        self.sessions
            .get(session)
            .and_then(|r| r.scope.as_ref())
            .map(|sc| sc.paths.iter().any(|p| p == &target))
            .unwrap_or(false)
    }

    /// Set a session's role primitives or lens preset, refusing if held write scope violates the new limit.
    pub fn set_role(&mut self, session: &str, spec: &str) -> Result<String, String> {
        let (roles, lens, worker_limit) = resolve_role_or_lens(spec)?;
        if let Some(rec) = self.sessions.get(session) {
            if let Some(ref sc) = rec.scope {
                if !sc.paths.is_empty() {
                    if !roles.iter().any(|r| r == "worker") {
                        return Err(format!(
                            "session '{session}' holds {} file(s); release scope before switching to non-worker role '{spec}'",
                            sc.paths.len()
                        ));
                    }
                    if let Some(ref limits) = worker_limit {
                        let outside: Vec<&String> = sc
                            .paths
                            .iter()
                            .filter(|p| !limits.iter().any(|pref| p.starts_with(pref)))
                            .collect();
                        if !outside.is_empty() {
                            return Err(format!(
                                "session '{session}' holds files outside {} ({}); release scope first",
                                limits.join(", "),
                                outside.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")
                            ));
                        }
                    }
                }
            }
        }
        let entry = self
            .sessions
            .entry(session.to_string())
            .or_insert_with(|| SessionRecord {
                aim: String::new(),
                roles: default_roles(),
                lens: None,
                worker_limit: None,
                scope: None,
            });
        entry.roles = roles.clone();
        entry.lens = lens.clone();
        entry.worker_limit = worker_limit.clone();
        let label = lens
            .map(|l| format!("{l} [{}]", roles.join("+")))
            .unwrap_or_else(|| roles.join("+"));
        Ok(format!("{session} -> {label}"))
    }
}

/// Resolve a 3-primitive role spec (`worker`, `advisor`, `leader`, or `+`-combinations)
/// or an L1 lens preset (`ba`, `architect`, `qa`, `pm`) into `(roles, lens, worker_limit)`.
pub fn resolve_role_or_lens(
    spec: &str,
) -> Result<(Vec<String>, Option<String>, Option<Vec<String>>), String> {
    let raw = spec.trim().to_ascii_lowercase();
    match raw.as_str() {
        "ba" => Ok((
            vec!["advisor".into(), "worker".into()],
            Some("ba".into()),
            Some(vec!["docs/prototypes/".into(), "docs/specs/".into()]),
        )),
        "architect" => Ok((
            vec!["advisor".into(), "worker".into()],
            Some("architect".into()),
            Some(vec!["docs/trees/".into(), "docs/plan.md".into()]),
        )),
        "qa" => Ok((
            vec!["advisor".into(), "worker".into()],
            Some("qa".into()),
            Some(vec!["tests/".into(), "docs/debug/".into()]),
        )),
        "pm" => Ok((
            vec!["leader".into(), "advisor".into()],
            Some("pm".into()),
            Some(Vec::new()),
        )),
        _ => {
            let mut roles = Vec::new();
            for part in raw.split('+').map(str::trim).filter(|p| !p.is_empty()) {
                if !matches!(part, "worker" | "advisor" | "leader") {
                    return Err(format!(
                        "unknown role or lens '{part}' (primitives: worker, advisor, leader; lenses: ba, architect, qa, pm)"
                    ));
                }
                if !roles.iter().any(|r| r == part) {
                    roles.push(part.to_string());
                }
            }
            if roles.is_empty() {
                return Err("empty role specification".to_string());
            }
            let wlim = if roles.iter().any(|r| r == "worker") {
                None
            } else {
                Some(Vec::new())
            };
            Ok((roles, None, wlim))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_primitives_and_lenses_and_guards_held_scope() {
        let (roles, lens, wlim) = resolve_role_or_lens("qa").unwrap();
        assert_eq!(roles, vec!["advisor", "worker"]);
        assert_eq!(lens.as_deref(), Some("qa"));
        assert_eq!(wlim, Some(vec!["tests/".into(), "docs/debug/".into()]));

        let mut reg = SessionRegistry::default();
        reg.claim_scope("s1", "docs", &["/docs/backlog.md".into()]).unwrap();
        assert!(reg.set_role("s1", "ba").is_err());
        reg.release_scope("s1");
        assert!(reg.set_role("s1", "ba").unwrap().contains("ba [advisor+worker]"));
        assert!(reg.claim_scope("s1", "proto", &["/docs/prototypes/a.html".into()]).is_ok());
        assert!(reg.claim_scope("s1", "code", &["/src/main.rs".into()]).is_err());
    }

    #[test]
    fn enforces_exclusive_scope_and_role_limits() {
        let mut reg = SessionRegistry::default();
        reg.claim_scope("w1", "edit a", &["/src/new_file.rs".into()])
            .unwrap();
        assert!(reg.owns_path("w1", "/src/new_file.rs"));

        // Sibling session cannot claim an already-held path.
        assert!(reg
            .claim_scope("w2", "steal", &["/src/new_file.rs".into()])
            .is_err());

        // Pure advisor cannot claim write scope.
        reg.sessions.insert(
            "adv".into(),
            SessionRecord {
                aim: "review".into(),
                roles: vec!["advisor".into()],
                lens: None,
                worker_limit: None,
                scope: None,
            },
        );
        assert!(reg
            .claim_scope("adv", "edit", &["/docs/a.md".into()])
            .is_err());

        reg.release_scope("w1");
        assert!(!reg.owns_path("w1", "/src/new_file.rs"));
    }
}
