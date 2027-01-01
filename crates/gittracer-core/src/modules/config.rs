use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::data_dir::resolve_repo_data_dir;
use crate::error::{map_io_error, CoreError};
use crate::model::{
    ModuleConfig, ModuleRule, ModuleSource, MODULE_CONFIG_FILENAME, MODULE_HEURISTIC_VERSION,
};
use crate::normalize::host_path_to_string;

/// Canonical module resolution output for a repository-relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedModule {
    pub module_id: String,
    pub name: String,
    pub path_prefix: String,
    pub is_root: bool,
    pub source: ModuleSource,
}

/// Validated, canonicalized module rules paired with their deterministic SHA-256 fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveModuleRules {
    pub config: ModuleConfig,
    pub rules_fingerprint: String,
    pub config_json: String,
    pub source_path: Option<PathBuf>,
}

/// Derives a deterministic `mod-<sha256_16>` identifier scoped to `(repo_id, module_name)`.
#[must_use]
pub fn derive_module_id(repo_id: &str, name: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(repo_id.as_bytes());
    hasher.update(b":module:");
    hasher.update(name.as_bytes());
    let digest = hasher.finalize();

    let mut hex_prefix = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        hex_prefix.push(hex_nibble(byte >> 4));
        hex_prefix.push(hex_nibble(byte & 0x0f));
    }
    format!("mod-{hex_prefix}")
}

/// Resolves the optional local `modules.json` config path for `repo_id`.
pub fn resolve_module_config_path(repo_id: &str) -> Result<PathBuf, CoreError> {
    let data_dir = resolve_repo_data_dir(repo_id)?;
    Ok(data_dir.join(MODULE_CONFIG_FILENAME))
}

/// Loads, validates, and canonicalizes `<data_dir>/<repo_id>/modules.json` if present;
/// otherwise returns the default ADR-03 heuristic rules.
pub fn load_effective_module_rules(repo_id: &str) -> Result<EffectiveModuleRules, CoreError> {
    let cfg_path = resolve_module_config_path(repo_id)?;
    load_effective_module_rules_from_path(&cfg_path)
}

/// Loads and validates a module configuration from an explicit path if it exists.
pub fn load_effective_module_rules_from_path(
    cfg_path: &Path,
) -> Result<EffectiveModuleRules, CoreError> {
    let (raw_config, source_path) = match fs::read_to_string(cfg_path) {
        Ok(contents) => {
            let parsed: ModuleConfig =
                serde_json::from_str(&contents).map_err(|err| CoreError::InvalidModuleConfig {
                    path: host_path_to_string(cfg_path),
                    reason: format!("JSON inválido: {err}"),
                })?;
            (parsed, Some(cfg_path.to_path_buf()))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => (ModuleConfig::default(), None),
        Err(err) => return Err(map_io_error(&err, cfg_path, "read_module_config")),
    };

    let display_path = host_path_to_string(cfg_path);
    let canonical = canonicalize_and_validate_config(raw_config, &display_path)?;
    let config_json =
        serde_json::to_string(&canonical).map_err(|err| CoreError::InvalidModuleConfig {
            path: display_path,
            reason: format!("No se pudo serializar la configuración canónica: {err}"),
        })?;
    let rules_fingerprint = compute_rules_fingerprint(&canonical);

    Ok(EffectiveModuleRules {
        config: canonical,
        rules_fingerprint,
        config_json,
        source_path,
    })
}

/// Validates and canonicalizes a [`ModuleConfig`], rejecting empty prefixes, unsafe segments,
/// duplicate names/prefixes, or zero cluster windows.
pub fn canonicalize_and_validate_config(
    raw: ModuleConfig,
    display_path: &str,
) -> Result<ModuleConfig, CoreError> {
    if raw.cluster_window_days == 0 {
        return Err(CoreError::InvalidModuleConfig {
            path: display_path.to_owned(),
            reason: "'cluster_window_days' debe ser un entero positivo (>= 1).".to_owned(),
        });
    }

    let mut container_set: HashSet<String> = HashSet::new();
    let mut containers: Vec<String> = Vec::with_capacity(raw.container_prefixes.len());
    for entry in raw.container_prefixes {
        let normalized = normalize_container_prefix(&entry, display_path)?;
        if container_set.insert(normalized.clone()) {
            containers.push(normalized);
        }
    }
    containers.sort();

    let mut seen_names: HashSet<String> = HashSet::new();
    let mut seen_prefixes: HashSet<String> = HashSet::new();
    let mut rules: Vec<ModuleRule> = Vec::with_capacity(raw.rules.len());

    for rule in raw.rules {
        let name = normalize_module_name(&rule.name, display_path)?;
        let path_prefix = normalize_rule_prefix(&rule.path_prefix, display_path)?;

        if !seen_names.insert(name.clone()) {
            return Err(CoreError::InvalidModuleConfig {
                path: display_path.to_owned(),
                reason: format!("Nombre de módulo duplicado: '{name}'."),
            });
        }
        if !seen_prefixes.insert(path_prefix.clone()) {
            return Err(CoreError::InvalidModuleConfig {
                path: display_path.to_owned(),
                reason: format!("Prefijo de ruta duplicado: '{path_prefix}'."),
            });
        }

        rules.push(ModuleRule { name, path_prefix });
    }

    // Sort longest prefix first for deterministic display and matching.
    rules.sort_by(|a, b| {
        b.path_prefix
            .len()
            .cmp(&a.path_prefix.len())
            .then_with(|| a.path_prefix.cmp(&b.path_prefix))
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(ModuleConfig {
        container_prefixes: containers,
        rules,
        cluster_window_days: raw.cluster_window_days,
    })
}

/// Computes a deterministic SHA-256 fingerprint over the effective ADR-03 module rules.
#[must_use]
pub fn compute_rules_fingerprint(config: &ModuleConfig) -> String {
    let mut containers = config.container_prefixes.clone();
    containers.sort();

    let mut rules = config.rules.clone();
    rules.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.path_prefix.cmp(&b.path_prefix))
    });

    let mut hasher = Sha256::new();
    hasher.update(b"adr03-v");
    hasher.update(MODULE_HEURISTIC_VERSION.to_string().as_bytes());
    hasher.update(b"\0containers:");
    for c in &containers {
        hasher.update(c.as_bytes());
        hasher.update(b",");
    }
    hasher.update(b"\0rules:");
    for r in &rules {
        hasher.update(r.name.as_bytes());
        hasher.update(b"=>");
        hasher.update(r.path_prefix.as_bytes());
        hasher.update(b";");
    }
    hasher.update(b"\0window:");
    hasher.update(config.cluster_window_days.to_string().as_bytes());

    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(hex_nibble(byte >> 4));
        out.push(hex_nibble(byte & 0x0f));
    }
    out
}

/// Resolves a normalized repository-relative file path to its module per ADR-03:
/// 1. Explicit rules win by longest matching prefix (exact file match or directory boundary).
/// 2. Root files (no `/`) map to reserved module `root` (`is_root = true`).
/// 3. Paths under a container prefix (`crates/`, `packages/`, `apps/`) with >= 3 segments group at 2nd level.
/// 4. All other paths with a directory segment group at 1st level.
#[must_use]
pub fn resolve_module_for_path(
    repo_id: &str,
    repo_relative_path: &str,
    config: &ModuleConfig,
) -> ResolvedModule {
    let normalized = sanitize_path_for_match(repo_relative_path);

    // 1. Longest explicit prefix match
    let mut best_rule: Option<&ModuleRule> = None;
    for rule in &config.rules {
        if rule_matches_path(&rule.path_prefix, &normalized) {
            let replace = match best_rule {
                None => true,
                Some(prev) => {
                    rule.path_prefix.len() > prev.path_prefix.len()
                        || (rule.path_prefix.len() == prev.path_prefix.len()
                            && rule.name < prev.name)
                }
            };
            if replace {
                best_rule = Some(rule);
            }
        }
    }

    if let Some(rule) = best_rule {
        let is_root = rule.name == "root";
        return ResolvedModule {
            module_id: derive_module_id(repo_id, &rule.name),
            name: rule.name.clone(),
            path_prefix: rule.path_prefix.clone(),
            is_root,
            source: ModuleSource::Explicit,
        };
    }

    // 2. Fallback heuristic
    let mut segments = normalized.split('/');
    let Some(first) = segments.next() else {
        return root_module(repo_id);
    };
    let Some(second) = segments.next() else {
        return root_module(repo_id);
    };
    let has_third = segments.next().is_some();

    if has_third && config.container_prefixes.iter().any(|c| c == first) {
        let name = format!("{first}/{second}");
        let path_prefix = format!("{name}/");
        return ResolvedModule {
            module_id: derive_module_id(repo_id, &name),
            name,
            path_prefix,
            is_root: false,
            source: ModuleSource::Heuristic,
        };
    }

    let name = first.to_owned();
    let path_prefix = format!("{name}/");
    ResolvedModule {
        module_id: derive_module_id(repo_id, &name),
        name,
        path_prefix,
        is_root: false,
        source: ModuleSource::Heuristic,
    }
}

/// Builds the reserved `root` module descriptor for a repository.
#[must_use]
pub fn root_module(repo_id: &str) -> ResolvedModule {
    ResolvedModule {
        module_id: derive_module_id(repo_id, "root"),
        name: "root".to_owned(),
        path_prefix: String::new(),
        is_root: true,
        source: ModuleSource::Root,
    }
}

/// Builds explicit [`ResolvedModule`] descriptors declared in `config.rules` (including empty modules).
#[must_use]
pub fn explicit_modules_from_config(repo_id: &str, config: &ModuleConfig) -> Vec<ResolvedModule> {
    config
        .rules
        .iter()
        .map(|rule| ResolvedModule {
            module_id: derive_module_id(repo_id, &rule.name),
            name: rule.name.clone(),
            path_prefix: rule.path_prefix.clone(),
            is_root: rule.name == "root",
            source: ModuleSource::Explicit,
        })
        .collect()
}

fn rule_matches_path(rule_prefix: &str, normalized_path: &str) -> bool {
    if rule_prefix.is_empty() {
        return !normalized_path.contains('/');
    }
    if rule_prefix.ends_with('/') {
        normalized_path.starts_with(rule_prefix)
    } else {
        normalized_path == rule_prefix
            || normalized_path
                .strip_prefix(rule_prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    }
}

fn sanitize_path_for_match(raw: &str) -> String {
    let mut s = raw.replace('\\', "/");
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_owned();
    }
    while let Some(stripped) = s.strip_prefix('/') {
        s = stripped.to_owned();
    }
    s
}

fn normalize_container_prefix(raw: &str, display_path: &str) -> Result<String, CoreError> {
    let mut cleaned = raw.trim().replace('\\', "/");
    while let Some(stripped) = cleaned.strip_prefix("./") {
        cleaned = stripped.to_owned();
    }
    let trimmed = cleaned.trim_matches('/');
    if trimmed.is_empty() || trimmed.contains('/') || trimmed == ".." || trimmed == "." {
        return Err(CoreError::InvalidModuleConfig {
            path: display_path.to_owned(),
            reason: format!(
                "Prefijo contenedor inválido '{raw}'. Debe ser un único nombre de directorio."
            ),
        });
    }
    Ok(trimmed.to_owned())
}

fn normalize_module_name(raw: &str, display_path: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim().replace('\\', "/");
    let cleaned = trimmed.trim_matches('/');
    if cleaned.is_empty()
        || cleaned
            .split('/')
            .any(|seg| seg.is_empty() || seg == ".." || seg == ".")
    {
        return Err(CoreError::InvalidModuleConfig {
            path: display_path.to_owned(),
            reason: format!("Nombre de módulo inválido: '{raw}'."),
        });
    }
    Ok(cleaned.to_owned())
}

fn normalize_rule_prefix(raw: &str, display_path: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return Err(CoreError::InvalidModuleConfig {
            path: display_path.to_owned(),
            reason: "El campo 'path_prefix' no puede estar vacío.".to_owned(),
        });
    }
    let mut cleaned = trimmed.as_str();
    while let Some(stripped) = cleaned.strip_prefix("./") {
        cleaned = stripped;
    }
    if cleaned.starts_with('/') {
        return Err(CoreError::InvalidModuleConfig {
            path: display_path.to_owned(),
            reason: format!(
                "El prefijo '{raw}' debe ser relativo a la raíz del repositorio (sin '/' inicial)."
            ),
        });
    }
    let without_trailing = cleaned.trim_end_matches('/');
    if without_trailing.is_empty()
        || without_trailing
            .split('/')
            .any(|seg| seg.is_empty() || seg == ".." || seg == ".")
    {
        return Err(CoreError::InvalidModuleConfig {
            path: display_path.to_owned(),
            reason: format!("Prefijo de ruta inválido: '{raw}'."),
        });
    }

    if cleaned.ends_with('/') {
        Ok(format!("{without_trailing}/"))
    } else {
        Ok(without_trailing.to_owned())
    }
}

const fn hex_nibble(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'a' + (nibble - 10)) as char,
        _ => '0',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adr03_default_heuristic_handles_root_containers_and_first_level() {
        let cfg = ModuleConfig::default();

        let root = resolve_module_for_path("repo-1", "README.md", &cfg);
        assert_eq!(root.name, "root");
        assert!(root.is_root);
        assert_eq!(root.source, ModuleSource::Root);

        let root_win = resolve_module_for_path("repo-1", r".\Cargo.toml", &cfg);
        assert_eq!(root_win.name, "root");
        assert_eq!(root_win.module_id, root.module_id);

        let auth = resolve_module_for_path("repo-1", "crates/auth/src/lib.rs", &cfg);
        assert_eq!(auth.name, "crates/auth");
        assert_eq!(auth.path_prefix, "crates/auth/");
        assert!(!auth.is_root);
        assert_eq!(auth.source, ModuleSource::Heuristic);

        let pkg = resolve_module_for_path("repo-1", r"packages\ui\index.ts", &cfg);
        assert_eq!(pkg.name, "packages/ui");

        let container_root_file = resolve_module_for_path("repo-1", "crates/README.md", &cfg);
        assert_eq!(container_root_file.name, "crates");

        let docs = resolve_module_for_path("repo-1", "docs/guide/intro.md", &cfg);
        assert_eq!(docs.name, "docs");
        assert_eq!(docs.path_prefix, "docs/");
    }

    #[test]
    fn explicit_rules_prefer_longest_matching_prefix_and_boundary() {
        let cfg = canonicalize_and_validate_config(
            ModuleConfig {
                container_prefixes: vec!["crates".to_owned()],
                rules: vec![
                    ModuleRule {
                        name: "auth".to_owned(),
                        path_prefix: "crates/auth/".to_owned(),
                    },
                    ModuleRule {
                        name: "auth-tokens".to_owned(),
                        path_prefix: "crates/auth/src/tokens/".to_owned(),
                    },
                    ModuleRule {
                        name: "billing-cfg".to_owned(),
                        path_prefix: "crates/billing/Cargo.toml".to_owned(),
                    },
                ],
                cluster_window_days: 7,
            },
            "modules.json",
        )
        .expect("valid config");

        assert_eq!(
            resolve_module_for_path("r", "crates/auth/src/lib.rs", &cfg).name,
            "auth"
        );
        assert_eq!(
            resolve_module_for_path("r", "crates/auth/src/tokens/jwt.rs", &cfg).name,
            "auth-tokens"
        );
        assert_eq!(
            resolve_module_for_path("r", "crates/billing/Cargo.toml", &cfg).name,
            "billing-cfg"
        );
        // Must NOT match "crates/billing/Cargo.toml.bak"
        assert_eq!(
            resolve_module_for_path("r", "crates/billing/Cargo.toml.bak", &cfg).name,
            "crates/billing"
        );
        assert_eq!(
            resolve_module_for_path("r", "crates/auth/src/lib.rs", &cfg).source,
            ModuleSource::Explicit
        );
    }

    #[test]
    fn invalid_module_config_is_rejected() {
        let dup_name = ModuleConfig {
            rules: vec![
                ModuleRule {
                    name: "auth".to_owned(),
                    path_prefix: "a/".to_owned(),
                },
                ModuleRule {
                    name: "auth".to_owned(),
                    path_prefix: "b/".to_owned(),
                },
            ],
            ..ModuleConfig::default()
        };
        assert!(matches!(
            canonicalize_and_validate_config(dup_name, "modules.json"),
            Err(CoreError::InvalidModuleConfig { .. })
        ));

        let empty_prefix = ModuleConfig {
            rules: vec![ModuleRule {
                name: "x".to_owned(),
                path_prefix: "   ".to_owned(),
            }],
            ..ModuleConfig::default()
        };
        assert!(matches!(
            canonicalize_and_validate_config(empty_prefix, "modules.json"),
            Err(CoreError::InvalidModuleConfig { .. })
        ));

        let zero_window = ModuleConfig {
            cluster_window_days: 0,
            ..ModuleConfig::default()
        };
        assert!(matches!(
            canonicalize_and_validate_config(zero_window, "modules.json"),
            Err(CoreError::InvalidModuleConfig { .. })
        ));
    }

    #[test]
    fn rules_fingerprint_is_order_independent_and_sensitive_to_changes() {
        let a = canonicalize_and_validate_config(
            ModuleConfig {
                container_prefixes: vec!["apps".to_owned(), "crates".to_owned()],
                rules: vec![
                    ModuleRule {
                        name: "one".to_owned(),
                        path_prefix: "one/".to_owned(),
                    },
                    ModuleRule {
                        name: "two".to_owned(),
                        path_prefix: "two/".to_owned(),
                    },
                ],
                cluster_window_days: 7,
            },
            "m.json",
        )
        .expect("a");
        let b = canonicalize_and_validate_config(
            ModuleConfig {
                container_prefixes: vec!["crates".to_owned(), "apps".to_owned()],
                rules: vec![
                    ModuleRule {
                        name: "two".to_owned(),
                        path_prefix: "two/".to_owned(),
                    },
                    ModuleRule {
                        name: "one".to_owned(),
                        path_prefix: "one/".to_owned(),
                    },
                ],
                cluster_window_days: 7,
            },
            "m.json",
        )
        .expect("b");
        assert_eq!(compute_rules_fingerprint(&a), compute_rules_fingerprint(&b));

        let c = ModuleConfig {
            cluster_window_days: 14,
            ..b
        };
        assert_ne!(compute_rules_fingerprint(&a), compute_rules_fingerprint(&c));
    }
}
