//! Block-level document diff for the compare view's "差异" mode.
//!
//! Both documents are split into blocks and matched with a longest-common-
//! subsequence pass. Unmatched blocks are flagged as removed (left) or added
//! (right). The result is returned as aligned pairs so the UI can render both
//! sides as one row grid: added/removed blocks get a placeholder on the other
//! side and both panes always keep the same vertical position.

use crate::markdown;

#[derive(Clone)]
pub struct DiffRow {
    /// Source text of the block (kept as Markdown so structure stays visible).
    pub text: String,
    /// This block has no match on the other side.
    pub changed: bool,
}

#[derive(Clone)]
pub struct DiffPair {
    pub left: Option<DiffRow>,
    pub right: Option<DiffRow>,
}

pub struct DiffResult {
    /// Aligned rows in display order (None marks an insertion/deletion gap).
    pub pairs: Vec<DiffPair>,
    /// Number of unmatched blocks on both sides (0.47 `changes`).
    pub changes: usize,
}

impl DiffResult {
    pub fn left_rows(&self) -> impl Iterator<Item = &DiffRow> {
        self.pairs.iter().filter_map(|p| p.left.as_ref())
    }

    pub fn right_rows(&self) -> impl Iterator<Item = &DiffRow> {
        self.pairs.iter().filter_map(|p| p.right.as_ref())
    }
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

fn row(b: RawBlock, changed: bool) -> DiffRow {
    DiffRow {
        text: b.text,
        changed,
    }
}

/// Combine an adjacent left-only deletion and right-only insertion into one
/// replacement row so a modified paragraph stays side by side.
fn merge_replacements(raw: Vec<DiffPair>) -> Vec<DiffPair> {
    let mut out: Vec<DiffPair> = Vec::with_capacity(raw.len());
    for pair in raw {
        if let Some(last) = out.last_mut() {
            let last_left_only = last.left.is_some() && last.right.is_none();
            let last_right_only = last.left.is_none() && last.right.is_some();
            let cur_left_only = pair.left.is_some() && pair.right.is_none();
            let cur_right_only = pair.left.is_none() && pair.right.is_some();
            if (last_left_only && cur_right_only) || (last_right_only && cur_left_only) {
                if last.left.is_none() {
                    last.left = pair.left;
                }
                if last.right.is_none() {
                    last.right = pair.right;
                }
                continue;
            }
        }
        out.push(pair);
    }
    out
}

const LCS_LIMIT: usize = 1_500_000;

pub fn compute(left_md: &str, right_md: &str) -> DiffResult {
    let left = blocks_of(left_md);
    let right = blocks_of(right_md);
    let n = left.len();
    let m = right.len();

    let mut changes = 0usize;
    let mut pairs: Vec<DiffPair> = Vec::with_capacity(n.max(m));

    if n * m > LCS_LIMIT {
        // Degenerate fallback for huge documents: pair by index and mark every
        // block changed (the UI still renders the two sides aligned).
        changes = n + m;
        let mut li = left.into_iter();
        let mut ri = right.into_iter();
        loop {
            let l = li.next();
            let r = ri.next();
            if l.is_none() && r.is_none() {
                break;
            }
            pairs.push(DiffPair {
                left: l.map(|b| row(b, true)),
                right: r.map(|b| row(b, true)),
            });
        }
    } else if n == 0 || m == 0 {
        changes = n + m;
        pairs.extend(left.into_iter().map(|b| DiffPair {
            left: Some(row(b, true)),
            right: None,
        }));
        pairs.extend(right.into_iter().map(|b| DiffPair {
            left: None,
            right: Some(row(b, true)),
        }));
    } else {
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
        let mut raw: Vec<DiffPair> = Vec::with_capacity(n + m);
        while i < n && j < m {
            if left[i].key == right[j].key {
                raw.push(DiffPair {
                    left: Some(row(RawBlock { key: left[i].key.clone(), text: left[i].text.clone() }, false)),
                    right: Some(row(RawBlock { key: right[j].key.clone(), text: right[j].text.clone() }, false)),
                });
                i += 1;
                j += 1;
            } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
                raw.push(DiffPair {
                    left: Some(DiffRow { text: left[i].text.clone(), changed: true }),
                    right: None,
                });
                changes += 1;
                i += 1;
            } else {
                raw.push(DiffPair {
                    left: None,
                    right: Some(DiffRow { text: right[j].text.clone(), changed: true }),
                });
                changes += 1;
                j += 1;
            }
        }
        while i < n {
            raw.push(DiffPair {
                left: Some(DiffRow { text: left[i].text.clone(), changed: true }),
                right: None,
            });
            changes += 1;
            i += 1;
        }
        while j < m {
            raw.push(DiffPair {
                left: None,
                right: Some(DiffRow { text: right[j].text.clone(), changed: true }),
            });
            changes += 1;
            j += 1;
        }
        pairs = merge_replacements(raw);
    }

    DiffResult { pairs, changes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_documents_have_no_changes() {
        let md = "# T\n\nhello\n\n- a\n- b\n";
        let d = compute(md, md);
        assert_eq!(d.changes, 0);
        assert!(d.left_rows().all(|r| !r.changed));
        assert!(d.right_rows().all(|r| !r.changed));
        assert!(d.pairs.iter().all(|p| p.left.is_some() && p.right.is_some()));
    }

    #[test]
    fn detects_added_and_removed_blocks() {
        let left = "# T\n\nalpha\n\nbeta\n";
        let right = "# T\n\nalpha\n\ngamma\n";
        let d = compute(left, right);
        assert_eq!(d.changes, 2);
        // The replacement pair is merged so both sides stay aligned in one row.
        assert_eq!(d.pairs.len(), 3);
        let last = d.pairs.last().unwrap();
        assert_eq!(last.left.as_ref().unwrap().text, "beta");
        assert_eq!(last.right.as_ref().unwrap().text, "gamma");
        assert!(last.left.as_ref().unwrap().changed);
        assert!(last.right.as_ref().unwrap().changed);
    }

    #[test]
    fn inserted_block_gets_a_placeholder_row() {
        let left = "# T\n\nalpha\n\nbeta\n";
        let right = "# T\n\nalpha\n\ninserted\n\nbeta\n";
        let d = compute(left, right);
        assert_eq!(d.changes, 1);
        assert_eq!(d.pairs.len(), 4);
        let inserted = &d.pairs[2];
        assert!(inserted.left.is_none());
        assert_eq!(inserted.right.as_ref().unwrap().text, "inserted");
        assert!(inserted.right.as_ref().unwrap().changed);
        // Following blocks still line up as a pair (no per-side shift).
        assert_eq!(d.pairs[3].left.as_ref().unwrap().text, "beta");
        assert_eq!(d.pairs[3].right.as_ref().unwrap().text, "beta");
    }
}