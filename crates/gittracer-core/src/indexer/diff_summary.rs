use git2::{Diff, DiffDelta, Patch};

use crate::model::DiffSummaryLimits;

/// Default maximum bytes stored for a single file's `diff_summary` (4 KB).
pub const MAX_DIFF_SUMMARY_BYTES_PER_FILE: usize = 4_096;

/// Default maximum lines stored for a single file's `diff_summary`.
pub const MAX_DIFF_SUMMARY_LINES_PER_FILE: usize = 100;

/// Default maximum aggregate bytes stored across all files in a single commit (16 KB).
pub const MAX_DIFF_SUMMARY_BYTES_PER_COMMIT: usize = 16_384;

/// Explicit marker appended whenever a `diff_summary` is truncated.
pub const TRUNCATED_MARKER: &str = "\n[... truncated]";

impl DiffSummaryLimits {
    /// Returns the default MVP truncation budgets (4 KB / 100 lines per file, 16 KB per commit).
    #[must_use]
    pub const fn mvp_defaults() -> Self {
        Self {
            max_bytes_per_file: MAX_DIFF_SUMMARY_BYTES_PER_FILE,
            max_lines_per_file: MAX_DIFF_SUMMARY_LINES_PER_FILE,
            max_bytes_per_commit: MAX_DIFF_SUMMARY_BYTES_PER_COMMIT,
        }
    }
}

impl Default for DiffSummaryLimits {
    fn default() -> Self {
        Self::mvp_defaults()
    }
}

/// Formats a compact header line for a file change without exposing binary bytes.
#[must_use]
pub fn format_change_header(
    change_type: &str,
    path: &str,
    old_path: Option<&str>,
    is_binary: bool,
) -> String {
    let prefix = if is_binary { "[binary] " } else { "" };
    if let Some(old) = old_path {
        format!("{prefix}{change_type} {old} -> {path}")
    } else {
        format!("{prefix}{change_type} {path}")
    }
}

/// Input parameters for extracting a bounded summary from a single [`DiffDelta`].
pub struct DeltaSummaryRequest<'a> {
    pub delta_index: usize,
    pub delta: &'a DiffDelta<'a>,
    pub change_type: &'a str,
    pub path: &'a str,
    pub old_path: Option<&'a str>,
    pub remaining_commit_bytes: usize,
    pub limits: DiffSummaryLimits,
}

/// Extracts a bounded, deterministic UTF-8 `diff_summary` for a single delta inside `diff`,
/// respecting both per-file limits and the remaining commit-level byte budget.
/// Returns `(summary, bytes_consumed)`.
pub fn extract_delta_diff_summary(
    diff: &Diff<'_>,
    req: &DeltaSummaryRequest<'_>,
) -> (String, usize) {
    let delta_index = req.delta_index;
    let delta = req.delta;
    let change_type = req.change_type;
    let path = req.path;
    let old_path = req.old_path;
    let remaining_commit_bytes = req.remaining_commit_bytes;
    let limits = req.limits;

    let is_binary =
        delta.flags().is_binary() || delta.old_file().is_binary() || delta.new_file().is_binary();

    let header = format_change_header(change_type, path, old_path, is_binary);

    let effective_budget = limits.max_bytes_per_file.min(remaining_commit_bytes);
    if effective_budget == 0 {
        return (String::new(), 0);
    }

    if is_binary {
        let bounded = truncate_utf8_with_marker(&header, effective_budget);
        let len = bounded.len();
        return (bounded, len);
    }

    let mut summary = header;
    let mut lines_written: usize = 1;
    let mut truncated = false;
    let mut saw_binary_bytes = false;

    if summary.len() >= effective_budget || lines_written >= limits.max_lines_per_file {
        let bounded = truncate_utf8_with_marker(&summary, effective_budget);
        let len = bounded.len();
        return (bounded, len);
    }

    let max_body_budget = effective_budget.saturating_sub(TRUNCATED_MARKER.len());

    if let Ok(Some(mut patch)) = Patch::from_diff(diff, delta_index) {
        if patch.delta().flags().is_binary()
            || patch.delta().old_file().is_binary()
            || patch.delta().new_file().is_binary()
        {
            let binary_header = format_change_header(change_type, path, old_path, true);
            let bounded = truncate_utf8_with_marker(&binary_header, effective_budget);
            let len = bounded.len();
            return (bounded, len);
        }

        let _ = patch.print(&mut |_d, _hunk, line| {
            let origin = line.origin();
            if origin == 'B' {
                saw_binary_bytes = true;
                return false;
            }

            let content = line.content();
            if content.contains(&0) {
                saw_binary_bytes = true;
                return false;
            }

            if lines_written >= limits.max_lines_per_file {
                truncated = true;
                return false;
            }

            if !matches!(origin, 'H' | '+' | '-' | ' ') {
                return true;
            }

            let decoded = String::from_utf8_lossy(content);
            let normalized = decoded.trim_end_matches(&['\r', '\n'][..]);

            // Keep line addition O(1) and bounded to UTF-8 boundaries.
            let needed_prefix = if origin == 'H' { "\n" } else { "\n " };
            let candidate_len = summary.len() + needed_prefix.len() + normalized.len();
            if candidate_len > max_body_budget {
                truncated = true;
                let available = max_body_budget.saturating_sub(summary.len() + needed_prefix.len());
                if available > 0 && summary.len() + needed_prefix.len() < max_body_budget {
                    summary.push('\n');
                    if origin != 'H' {
                        summary.push(origin);
                    }
                    let slice = floor_utf8_slice(normalized, available);
                    summary.push_str(slice);
                }
                return false;
            }

            summary.push('\n');
            if origin != 'H' {
                summary.push(origin);
            }
            summary.push_str(normalized);
            lines_written += 1;
            true
        });
    }

    if saw_binary_bytes {
        let binary_header = format_change_header(change_type, path, old_path, true);
        let bounded = truncate_utf8_with_marker(&binary_header, effective_budget);
        let len = bounded.len();
        return (bounded, len);
    }

    if truncated {
        let target = effective_budget.saturating_sub(TRUNCATED_MARKER.len());
        if summary.len() > target {
            summary = floor_utf8_slice(&summary, target).to_owned();
        }
        if effective_budget >= TRUNCATED_MARKER.len() {
            summary.push_str(TRUNCATED_MARKER);
        } else {
            summary = truncate_utf8_with_marker(&summary, effective_budget);
        }
    } else if summary.len() > effective_budget {
        summary = truncate_utf8_with_marker(&summary, effective_budget);
    }

    let len = summary.len();
    (summary, len)
}

/// Truncates `text` to at most `max_bytes` on a valid UTF-8 character boundary.
/// When truncation occurs and space allows, appends [`TRUNCATED_MARKER`].
#[must_use]
pub fn truncate_utf8_with_marker(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    if max_bytes == 0 {
        return String::new();
    }
    if max_bytes <= TRUNCATED_MARKER.len() {
        return floor_utf8_slice(text, max_bytes).to_owned();
    }
    let prefix_budget = max_bytes - TRUNCATED_MARKER.len();
    let mut out = String::with_capacity(max_bytes);
    out.push_str(floor_utf8_slice(text, prefix_budget));
    out.push_str(TRUNCATED_MARKER);
    out
}

/// Returns the longest UTF-8-valid prefix of `text` whose byte length is `<= max_bytes`.
#[must_use]
pub fn floor_utf8_slice(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Enforces line and byte budgets on an already-materialized summary string (pure helper for tests).
#[must_use]
pub fn bound_summary_text(text: &str, max_bytes: usize, max_lines: usize) -> String {
    let normalized = text.replace("\r\n", "\n");
    if max_bytes == 0 || max_lines == 0 {
        return String::new();
    }

    let mut out = String::new();
    let mut truncated = false;
    let body_budget = max_bytes.saturating_sub(TRUNCATED_MARKER.len());

    for (lines_count, line) in normalized.split('\n').enumerate() {
        if lines_count >= max_lines {
            truncated = true;
            break;
        }
        let sep_len = usize::from(!out.is_empty());
        if out.len() + sep_len + line.len() > max_bytes {
            truncated = true;
            if out.len() + sep_len < body_budget {
                if sep_len == 1 {
                    out.push('\n');
                }
                let avail = body_budget - out.len();
                out.push_str(floor_utf8_slice(line, avail));
            }
            break;
        }
        if sep_len == 1 {
            out.push('\n');
        }
        out.push_str(line);
    }

    if truncated {
        let target = max_bytes.saturating_sub(TRUNCATED_MARKER.len());
        if out.len() > target {
            out = floor_utf8_slice(&out, target).to_owned();
        }
        if max_bytes >= TRUNCATED_MARKER.len() {
            out.push_str(TRUNCATED_MARKER);
        } else {
            out = floor_utf8_slice(&out, max_bytes).to_owned();
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_header_contains_no_raw_bytes_and_marks_binary() {
        let header = format_change_header("add", "assets/logo.png", None, true);
        assert_eq!(header, "[binary] add assets/logo.png");
        let ren = format_change_header("rename", "assets/v2.png", Some("assets/v1.png"), true);
        assert_eq!(ren, "[binary] rename assets/v1.png -> assets/v2.png");
    }

    #[test]
    fn truncate_utf8_with_marker_respects_multibyte_boundaries_and_budget() {
        let sample = "línea con acentos y símbolos: áéíóú — 🚀🔥✨";
        for budget in 0..=sample.len() + 4 {
            let truncated = truncate_utf8_with_marker(sample, budget);
            assert!(
                truncated.len() <= budget,
                "budget {budget} exceeded by {} bytes",
                truncated.len()
            );
            if sample.len() > budget && budget > TRUNCATED_MARKER.len() {
                assert!(truncated.ends_with(TRUNCATED_MARKER));
            }
        }
    }

    #[test]
    fn bound_summary_text_enforces_line_and_byte_caps_deterministically() {
        let lines: Vec<String> = (0..250).map(|i| format!("+line-{i:03} payload")).collect();
        let big = lines.join("\n");

        let out1 = bound_summary_text(
            &big,
            MAX_DIFF_SUMMARY_BYTES_PER_FILE,
            MAX_DIFF_SUMMARY_LINES_PER_FILE,
        );
        let out2 = bound_summary_text(
            &big,
            MAX_DIFF_SUMMARY_BYTES_PER_FILE,
            MAX_DIFF_SUMMARY_LINES_PER_FILE,
        );

        assert_eq!(out1, out2);
        assert!(out1.len() <= MAX_DIFF_SUMMARY_BYTES_PER_FILE);
        assert!(out1.ends_with(TRUNCATED_MARKER));
        // 100 content lines + 1 blank line from leading \n of TRUNCATED_MARKER? Marker starts with \n.
        assert!(out1.lines().count() <= MAX_DIFF_SUMMARY_LINES_PER_FILE + 2);
    }

    #[test]
    fn bound_summary_text_enforces_4kb_limit_on_single_giant_line() {
        let giant = format!("+{}", "x".repeat(20_000));
        let out = bound_summary_text(
            &giant,
            MAX_DIFF_SUMMARY_BYTES_PER_FILE,
            MAX_DIFF_SUMMARY_LINES_PER_FILE,
        );
        assert!(out.len() <= MAX_DIFF_SUMMARY_BYTES_PER_FILE);
        assert!(out.ends_with(TRUNCATED_MARKER));
    }
}
