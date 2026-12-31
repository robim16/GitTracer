use crate::model::OperationKind;

/// Information required to format a canonical commit message for a safe mutation.
pub struct CommitMessageInput<'a> {
    pub operation_kind: OperationKind,
    pub target_spec: &'a str,
    pub target_commit_hash: &'a str,
    pub applied_paths: &'a [String],
    pub rename_notes: &'a [(String, String)], // (old_path, current_path)
    pub user_message: Option<&'a str>,
    pub preview_id: &'a str,
}

/// Formats the canonical commit message enforcing `"asistido por gitTracer"`, explicit reason,
/// affected paths, and `preview_id` attribution (`SPEC-006`).
#[must_use]
pub fn format_mutation_commit_message(input: &CommitMessageInput<'_>) -> String {
    let short_hash: String = input.target_commit_hash.chars().take(7).collect();
    let trimmed_user = input
        .user_message
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let subject = match input.operation_kind {
        OperationKind::Restore => {
            let path = input
                .applied_paths
                .first()
                .map(String::as_str)
                .unwrap_or("archivo");
            let label = if input.target_spec.is_empty() {
                short_hash.as_str()
            } else {
                input.target_spec
            };
            format!("restore({path}): restaurar al estado de {label}")
        }
        OperationKind::PartialRevert => {
            let scope = if input.applied_paths.len() == 1 {
                input.applied_paths[0].clone()
            } else {
                format!("{} archivos", input.applied_paths.len())
            };
            format!("revert({scope}): revertir parcialmente {short_hash}")
        }
    };

    let reason = match (input.operation_kind, trimmed_user) {
        (_, Some(custom)) => custom.to_owned(),
        (OperationKind::Restore, None) => {
            format!("Regresión selectiva al estado histórico de {short_hash}")
        }
        (OperationKind::PartialRevert, None) => {
            format!("Reversión parcial acotada del commit {short_hash}")
        }
    };

    let routes = input
        .applied_paths
        .iter()
        .map(|path| {
            if let Some((old_path, _)) = input
                .rename_notes
                .iter()
                .find(|(_, current)| current == path)
            {
                format!("{path} (linaje desde {old_path})")
            } else {
                path.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    format!(
        "{subject}\n\nMotivo: {reason}\nRutas: {routes}\nOrigen: asistido por gitTracer\nPreview-ID: {}\n",
        input.preview_id
    )
}

#[cfg(test)]
mod tests {
    use super::{format_mutation_commit_message, CommitMessageInput};
    use crate::model::OperationKind;

    #[test]
    fn formats_restore_commit_message_with_rename_and_attribution() {
        let paths = vec!["pkg/core/gamma.txt".to_owned()];
        let renames = vec![("src/alpha.txt".to_owned(), "pkg/core/gamma.txt".to_owned())];
        let msg = format_mutation_commit_message(&CommitMessageInput {
            operation_kind: OperationKind::Restore,
            target_spec: "2026-03-01",
            target_commit_hash: "abcdef1234567890abcdef1234567890abcdef12",
            applied_paths: &paths,
            rename_notes: &renames,
            user_message: Some("Recuperar comportamiento estable"),
            preview_id: "prv-0123456789abcdef",
        });

        assert!(msg.starts_with("restore(pkg/core/gamma.txt): restaurar al estado de 2026-03-01"));
        assert!(msg.contains("Motivo: Recuperar comportamiento estable"));
        assert!(msg.contains("Rutas: pkg/core/gamma.txt (linaje desde src/alpha.txt)"));
        assert!(msg.contains("Origen: asistido por gitTracer"));
        assert!(msg.contains("Preview-ID: prv-0123456789abcdef"));
    }

    #[test]
    fn formats_partial_revert_commit_message_with_default_reason() {
        let paths = vec!["src/a.rs".to_owned(), "src/b.rs".to_owned()];
        let msg = format_mutation_commit_message(&CommitMessageInput {
            operation_kind: OperationKind::PartialRevert,
            target_spec: "1234567",
            target_commit_hash: "1234567890abcdef1234567890abcdef12345678",
            applied_paths: &paths,
            rename_notes: &[],
            user_message: None,
            preview_id: "prv-fedcba9876543210",
        });

        assert!(msg.starts_with("revert(2 archivos): revertir parcialmente 1234567"));
        assert!(msg.contains("Motivo: Reversión parcial acotada del commit 1234567"));
        assert!(msg.contains("Rutas: src/a.rs, src/b.rs"));
        assert!(msg.contains("Origen: asistido por gitTracer"));
        assert!(msg.contains("Preview-ID: prv-fedcba9876543210"));
    }
}
