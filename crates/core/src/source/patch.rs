//! A parser for the `apply_patch` format that Codex uses for file edits.
//!
//! ```text
//! *** Begin Patch
//! *** Update File: src/lib.rs
//! @@ fn main
//!  context
//! -old
//! +new
//! *** End Patch
//! ```

use crate::model::{EditOp, Hunk};

/// One file's part of a patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchFile {
    pub path: String,
    pub op: EditOp,
    pub hunks: Vec<Hunk>,
}

/// Parses an `apply_patch` body. Lines outside a file section are skipped, so
/// a malformed patch yields whatever files it could read.
pub fn parse_apply_patch(patch: &str) -> Vec<PatchFile> {
    let mut files: Vec<PatchFile> = Vec::new();
    let mut lines: Vec<&str> = Vec::new();

    fn flush(files: &mut [PatchFile], lines: &mut Vec<&str>) {
        if let Some(f) = files.last_mut()
            && !lines.is_empty()
        {
            f.hunks
                .push(Hunk::from_prefixed_lines(0, 0, lines.drain(..)));
        }
        lines.clear();
    }

    for line in patch.lines() {
        let header = |prefix: &str| line.strip_prefix(prefix).map(|p| p.trim().to_string());
        if let Some(path) = header("*** Add File: ") {
            flush(&mut files, &mut lines);
            files.push(PatchFile {
                path,
                op: EditOp::Create,
                hunks: Vec::new(),
            });
        } else if let Some(path) = header("*** Update File: ") {
            flush(&mut files, &mut lines);
            files.push(PatchFile {
                path,
                op: EditOp::Update,
                hunks: Vec::new(),
            });
        } else if let Some(path) = header("*** Delete File: ") {
            flush(&mut files, &mut lines);
            files.push(PatchFile {
                path,
                op: EditOp::Delete,
                hunks: Vec::new(),
            });
        } else if let Some(path) = header("*** Move to: ") {
            if let Some(f) = files.last_mut() {
                f.path = path;
            }
        } else if line.starts_with("@@") || line.starts_with("***") {
            flush(&mut files, &mut lines);
        } else if !files.is_empty() && matches!(line.chars().next(), Some('+' | '-' | ' ')) {
            lines.push(line);
        }
    }
    flush(&mut files, &mut lines);
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LineKind;

    #[test]
    fn parses_add_update_delete() {
        let patch = "*** Begin Patch\n*** Add File: a.txt\n+hello\n*** Update File: b.rs\n@@ fn x\n ctx\n-old\n+new\n@@\n-gone\n*** Delete File: c.rs\n*** End Patch\n";
        let files = parse_apply_patch(patch);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].op, EditOp::Create);
        assert_eq!(files[0].hunks[0].lines[0].text, "hello");
        assert_eq!(files[1].hunks.len(), 2);
        assert_eq!(files[1].hunks[0].lines[1].kind, LineKind::Remove);
        assert_eq!(files[2].op, EditOp::Delete);
        assert!(files[2].hunks.is_empty());
    }

    #[test]
    fn move_renames_the_file() {
        let files = parse_apply_patch("*** Update File: old.rs\n*** Move to: new.rs\n@@\n-a\n+b\n");
        assert_eq!(files[0].path, "new.rs");
    }
}
