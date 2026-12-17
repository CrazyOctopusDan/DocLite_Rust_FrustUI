//! Block-level document diff for the compare view's "差异" mode.
//!
//! Mirrors the 0.47 `buildDiffHtml` behaviour: both documents are split into
//! blocks, unchanged blocks are matched with a longest-common-subsequence
//! pass, and unmatched blocks are flagged as removed (left) or added
//! (right). The number of flagged blocks is reported as the change count.

use crate::markdown;

#[derive(Clone)]
pub struct DiffRow {
    /// Source text of the block (kept as Markdown so structure stays visible).
    pub text: String,
    /// This block has no match on the other side.
    pub changed: bool,
}

pub struct DiffResult {
    pub left: Vec<DiffRow>,
    pub right: Vec<DiffRow>,
    /// Number of unmatched blocks on both sides (0.47 `changes`).
    pub changes: usize,
}

struct RawBlock {
    key: String,
    text: String,
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn blocks_of(markdown: &str) -> Vec<RawBlock> {
    let doc = markdown::parse(markdown);
    let mut out = Vec::with_capacity(doc.blocks.len());
    for (i, block) in doc.blocks.iter().enumerate() {
        let src = doc
            .source_for_block(i)
            .unwrap_or_default()
            .trim_end()
            .to_string();
        let key = format!("{}:{}", block.kind.kind_name(), collapse_ws(&src));
        let text = if src.trim().is_empty() {
            block.kind.kind_name().to_string()
        } else {
            src
        };
        out.push(RawBlock { key, text });
    }
    out
}

const LCS_LIMIT: usize = 1_500_000;

pub fn compute(left_md: &str, right_md: &str) -> DiffResult {
    let left = blocks_of(left_md);
    let right = blocks_of(right_md);
    let n = left.len();
    let m = right.len();

    let mut left_changed = vec![false; n];
    let mut right_changed = vec![false; m];
    let mut changes = 0usize;

    if n * m > LCS_LIMIT {
        left_changed.fill(true);
        right_changed.fill(true);
        changes = n + m;
    } else if n > 0 && m > 0 {
        // dp[i][j] = LCS length of left[i..] and right[j..]
        let width = m + 1;
        let mut dp = vec![0u32; (n + 1) * width];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * width + j] = if left[i].key == right[j].key {
                    dp[(i + 1) * width + j + 1] + 1
                } else {
                    dp[(i + 1) * width + j].max(dp[i * width + j + 1])
                };
            }
        }
        let mut i = 0;
        let mut j = 0;
        while i < n && j < m {
            if left[i].key == right[j].key {
                i += 1;
                j += 1;
            } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
                left_changed[i] = true;
                changes += 1;
                i += 1;
            } else {
                right_changed[j] = true;
                changes += 1;
                j += 1;
            }
        }
        while i < n {
            left_changed[i] = true;
            changes += 1;
            i += 1;
        }
        while j < m {
            right_changed[j] = true;
            changes += 1;
            j += 1;
        }
    } else {
        changes = n + m;
        left_changed.fill(true);
        right_changed.fill(true);
    }

    let left_rows = left
        .into_iter()
        .zip(left_changed)
        .map(|(b, changed)| DiffRow {
            text: b.text,
            changed,
        })
        .collect();
    let right_rows = right
        .into_iter()
        .zip(right_changed)
        .map(|(b, changed)| DiffRow {
            text: b.text,
            changed,
        })
        .collect();
    DiffResult {
        left: left_rows,
        right: right_rows,
        changes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_documents_have_no_changes() {
        let md = "# T\n\nhello\n\n- a\n- b\n";
        let d = compute(md, md);
        assert_eq!(d.changes, 0);
        assert!(d.left.iter().all(|r| !r.changed));
    }

    #[test]
    fn detects_added_and_removed_blocks() {
        let left = "# T\n\nalpha\n\nbeta\n";
        let right = "# T\n\nalpha\n\ngamma\n";
        let d = compute(left, right);
        assert_eq!(d.changes, 2);
        assert!(d.left[2].changed);
        assert!(d.right[2].changed);
        assert!(!d.left[0].changed);
    }

    }