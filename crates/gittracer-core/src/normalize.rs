use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::{map_io_error, CoreError};

const MAX_SLUG_LEN: usize = 40;
const HASH_PREFIX_HEX_LEN: usize = 12;

/// Strips Windows verbatim prefixes (`\\?\` and `\\?\UNC\`) so host paths remain uniform and readable.
#[must_use]
pub fn strip_windows_verbatim(raw: &str) -> String {
    if let Some(unc_tail) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc_tail}");
    }
    if let Some(local_tail) = raw.strip_prefix(r"\\?\") {
        return local_tail.to_owned();
    }
    raw.to_owned()
}

/// Normalizes a host filesystem path for deterministic display and storage.
#[must_use]
pub fn normalize_host_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    PathBuf::from(strip_windows_verbatim(&raw))
}

/// Converts a host filesystem path to its normalized string representation.
#[must_use]
pub fn host_path_to_string(path: &Path) -> String {
    normalize_host_path(path).to_string_lossy().into_owned()
}

/// Validates that `input` points to an existing readable directory (following valid symlinks)
/// and returns its canonicalized, verbatim-stripped host path.
pub fn canonicalize_existing_dir(input: &Path) -> Result<PathBuf, CoreError> {
    let raw_display = input.to_string_lossy().into_owned();
    if input.as_os_str().is_empty() || raw_display.trim().is_empty() {
        return Err(CoreError::InvalidPath {
            path: raw_display,
            reason: "La ruta está vacía.".to_owned(),
        });
    }

    match fs::symlink_metadata(input) {
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(CoreError::InvalidPath {
                path: raw_display,
                reason: "La ruta especificada no existe.".to_owned(),
            });
        }
        Err(err) => return Err(map_io_error(&err, input, "inspect_path")),
    }

    let meta = match fs::metadata(input) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(CoreError::InvalidPath {
                path: raw_display,
                reason: "El enlace simbólico apunta a un destino inexistente.".to_owned(),
            });
        }
        Err(err) => return Err(map_io_error(&err, input, "inspect_target_metadata")),
    };

    if !meta.is_dir() {
        return Err(CoreError::InvalidPath {
            path: raw_display,
            reason: "La ruta apunta a un archivo regular en lugar de un directorio.".to_owned(),
        });
    }

    let canonical = match fs::canonicalize(input) {
        Ok(p) => p,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(CoreError::InvalidPath {
                path: raw_display,
                reason: "La ruta no pudo resolverse en el sistema de archivos.".to_owned(),
            });
        }
        Err(err) => return Err(map_io_error(&err, input, "canonicalize_path")),
    };

    Ok(normalize_host_path(&canonical))
}

/// Normalizes a repository-relative path using POSIX `/` separators without `./` or `..`.
pub fn normalize_repo_relative_path(raw: &str) -> Result<String, CoreError> {
    let unix_like = raw.replace('\\', "/");
    let path = Path::new(&unix_like);
    let mut parts: Vec<String> = Vec::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(seg) => {
                let text = seg.to_string_lossy();
                if !text.is_empty() {
                    parts.push(text.into_owned());
                }
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::InvalidPath {
                    path: raw.to_owned(),
                    reason: "La ruta interna no es relativa ni segura respecto a la raíz del repositorio.".to_owned(),
                });
            }
        }
    }

    if parts.is_empty() {
        return Err(CoreError::InvalidPath {
            path: raw.to_owned(),
            reason: "La ruta interna relativa está vacía.".to_owned(),
        });
    }

    Ok(parts.join("/"))
}

/// Extracts the display name of the repository root directory.
#[must_use]
pub fn repo_display_name(canonical_root: &Path) -> String {
    canonical_root
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("repository")
        .to_owned()
}

/// Derives a deterministic `<slug>-<sha256_12>` identifier from the canonical repository root.
#[must_use]
pub fn derive_repo_id(canonical_root: &Path) -> String {
    let raw_name = repo_display_name(canonical_root);
    let mut slug = String::new();
    let mut prev_dash = false;

    for ch in raw_name.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            slug.push(lower);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }

    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.len() > MAX_SLUG_LEN {
        slug.truncate(MAX_SLUG_LEN);
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    if slug.is_empty() {
        slug.push_str("repo");
    }

    let hash_input = host_path_to_string(canonical_root).replace('\\', "/");
    let mut hasher = Sha256::new();
    hasher.update(hash_input.as_bytes());
    let digest = hasher.finalize();

    let mut hex_prefix = String::with_capacity(HASH_PREFIX_HEX_LEN);
    for byte in digest.iter().take(HASH_PREFIX_HEX_LEN / 2) {
        hex_prefix.push(hex_nibble(byte >> 4));
        hex_prefix.push(hex_nibble(byte & 0x0f));
    }

    format!("{slug}-{hex_prefix}")
}

/// Derives a deterministic provisional `file_id` (`f-<sha256_16>`) from `(repo_id, normalized_path)`
/// prior to rename-tracking lineage introduced in SPEC-003.
#[must_use]
pub fn derive_provisional_file_id(repo_id: &str, normalized_path: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(repo_id.as_bytes());
    hasher.update(b":");
    hasher.update(normalized_path.as_bytes());
    let digest = hasher.finalize();

    let mut hex_prefix = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        hex_prefix.push(hex_nibble(byte >> 4));
        hex_prefix.push(hex_nibble(byte & 0x0f));
    }
    format!("f-{hex_prefix}")
}

/// Derives a deterministic lineage `file_id` (`f-<sha256_16>`) from `(repo_id, first_seen_commit, initial_path)`
/// so repeated full reindexes yield identical identifiers and recreated files at the same path remain distinct.
#[must_use]
pub fn derive_lineage_file_id(
    repo_id: &str,
    first_seen_commit: &str,
    initial_path: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(repo_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(first_seen_commit.as_bytes());
    hasher.update(b"\0");
    hasher.update(initial_path.as_bytes());
    let digest = hasher.finalize();

    let mut hex_prefix = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        hex_prefix.push(hex_nibble(byte >> 4));
        hex_prefix.push(hex_nibble(byte & 0x0f));
    }
    format!("f-{hex_prefix}")
}

/// Validates and lowercases a full or abbreviated commit hash (`7..=40` ASCII hex characters).
pub fn validate_commit_hash(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidCommitHash {
            hash: raw.to_owned(),
            reason: "El hash de commit está vacío.".to_owned(),
        });
    }
    if !(7..=40).contains(&trimmed.len()) {
        return Err(CoreError::InvalidCommitHash {
            hash: trimmed.to_owned(),
            reason: "La longitud debe estar entre 7 y 40 caracteres hexadecimales.".to_owned(),
        });
    }
    if !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::InvalidCommitHash {
            hash: trimmed.to_owned(),
            reason: "El hash contiene caracteres no hexadecimales.".to_owned(),
        });
    }
    Ok(trimmed.to_ascii_lowercase())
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
    use std::path::Path;

    use super::{
        derive_lineage_file_id, derive_repo_id, normalize_repo_relative_path,
        strip_windows_verbatim, validate_commit_hash,
    };

    #[test]
    fn strip_verbatim_handles_local_and_unc_prefixes() {
        assert_eq!(strip_windows_verbatim(r"\\?\C:\repo\dir"), r"C:\repo\dir");
        assert_eq!(
            strip_windows_verbatim(r"\\?\UNC\server\share\repo"),
            r"\\server\share\repo"
        );
        assert_eq!(strip_windows_verbatim("/tmp/repo"), "/tmp/repo");
    }

    #[test]
    fn normalize_repo_relative_path_enforces_posix_and_safety() {
        assert_eq!(
            normalize_repo_relative_path(r".\crates\core\lib.rs").expect("valid path"),
            "crates/core/lib.rs"
        );
        assert_eq!(
            normalize_repo_relative_path("./notes.txt").expect("valid root file"),
            "notes.txt"
        );
        assert!(normalize_repo_relative_path("").is_err());
        assert!(normalize_repo_relative_path("../secret").is_err());
        assert!(normalize_repo_relative_path("/abs/path").is_err());
    }

    #[test]
    fn derive_repo_id_is_deterministic_and_sanitized() {
        let id_a = derive_repo_id(Path::new("/tmp/My Cool Repo!!"));
        let id_b = derive_repo_id(Path::new("/tmp/My Cool Repo!!"));
        assert_eq!(id_a, id_b);
        assert!(id_a.starts_with("my-cool-repo-"));
        assert_eq!(id_a.len(), "my-cool-repo-".len() + 12);

        let fallback = derive_repo_id(Path::new("/tmp/___"));
        assert!(fallback.starts_with("repo-"));
    }

    #[test]
    fn derive_lineage_file_id_is_deterministic_and_sensitive_to_commit_and_path() {
        let a1 = derive_lineage_file_id("repo-1", "aaaaaaa1111111", "src/a.txt");
        let a2 = derive_lineage_file_id("repo-1", "aaaaaaa1111111", "src/a.txt");
        let b = derive_lineage_file_id("repo-1", "bbbbbbb2222222", "src/a.txt");
        let c = derive_lineage_file_id("repo-1", "aaaaaaa1111111", "src/b.txt");
        assert_eq!(a1, a2);
        assert!(a1.starts_with("f-"));
        assert_eq!(a1.len(), 18);
        assert_ne!(a1, b);
        assert_ne!(a1, c);
    }

    #[test]
    fn validate_commit_hash_accepts_short_and_full_hex_and_rejects_invalid() {
        assert_eq!(
            validate_commit_hash("ABCDEF0").expect("valid short hash"),
            "abcdef0"
        );
        let full = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(validate_commit_hash(full).expect("valid full hash"), full);
        assert!(validate_commit_hash("").is_err());
        assert!(validate_commit_hash("abc12").is_err());
        assert!(validate_commit_hash("zzzzzzz").is_err());
        assert!(validate_commit_hash(&format!("{full}0")).is_err());
    }
}
