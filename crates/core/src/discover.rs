//! Finds session logs on disk and says which session each file belongs to.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::SourceKind;

/// The directories Flightlog reads. Either may be absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
}

impl Roots {
    /// `~/.claude/projects` and `~/.codex/sessions`, overridden by
    /// `FLIGHTLOG_CLAUDE_DIR` and `FLIGHTLOG_CODEX_DIR` when set.
    pub fn from_env() -> Self {
        let home = dirs::home_dir();
        let pick = |var: &str, default: &[&str]| {
            std::env::var_os(var).map(PathBuf::from).or_else(|| {
                home.as_ref()
                    .map(|h| default.iter().fold(h.clone(), |p, part| p.join(part)))
            })
        };
        Roots {
            claude: pick("FLIGHTLOG_CLAUDE_DIR", &[".claude", "projects"]),
            codex: pick("FLIGHTLOG_CODEX_DIR", &[".codex", "sessions"]),
        }
    }

    /// Both roots under one demo directory, as `<dir>/claude` and `<dir>/codex`.
    pub fn under(dir: &Path) -> Self {
        Roots {
            claude: Some(dir.join("claude")),
            codex: Some(dir.join("codex")),
        }
    }

    /// The same roots with symlinks resolved. File watchers report real
    /// paths (on macOS, `/var` is `/private/var`). A root must be real too
    /// for `classify` to recognise the files under it.
    pub fn canonicalized(&self) -> Self {
        let real = |p: &Option<PathBuf>| {
            p.as_ref()
                .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
        };
        Roots {
            claude: real(&self.claude),
            codex: real(&self.codex),
        }
    }

    pub fn existing(&self) -> Vec<(SourceKind, &Path)> {
        let mut v = Vec::new();
        if let Some(p) = self.claude.as_deref().filter(|p| p.is_dir()) {
            v.push((SourceKind::ClaudeCode, p));
        }
        if let Some(p) = self.codex.as_deref().filter(|p| p.is_dir()) {
            v.push((SourceKind::Codex, p));
        }
        v
    }
}

/// One log file and the session it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFile {
    pub path: PathBuf,
    pub source: SourceKind,
    /// The session's id in the index, such as `claude_code:<uuid>`.
    pub session_id: String,
    /// Set for a subagent's own file.
    pub agent_id: Option<String>,
}

/// What Claude Code writes beside a subagent's log.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMeta {
    pub tool_use_id: Option<String>,
    pub description: Option<String>,
    pub agent_type: Option<String>,
}

impl SessionFile {
    /// Reads `agent-<id>.meta.json` beside a subagent log, when there is one.
    pub fn agent_meta(&self) -> Option<AgentMeta> {
        self.agent_id.as_ref()?;
        let meta = self.path.with_extension("meta.json");
        let text = fs::read_to_string(meta).ok()?;
        serde_json::from_str(&text).ok()
    }
}

fn session_id(source: SourceKind, id: &str) -> String {
    format!("{}:{id}", source.as_str())
}

/// Says which session `path` belongs to, or `None` if it isn't a session log.
pub fn classify(roots: &Roots, path: &Path) -> Option<SessionFile> {
    if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
        return None;
    }
    if let Some(root) = &roots.claude
        && let Ok(rel) = path.strip_prefix(root)
    {
        let parts: Vec<&str> = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => s.to_str(),
                _ => None,
            })
            .collect();
        return match parts.as_slice() {
            [_project, file] => {
                let stem = file.strip_suffix(".jsonl")?;
                Some(SessionFile {
                    path: path.to_path_buf(),
                    source: SourceKind::ClaudeCode,
                    session_id: session_id(SourceKind::ClaudeCode, stem),
                    agent_id: None,
                })
            }
            [_project, session, "subagents", file] => {
                let agent = file.strip_suffix(".jsonl")?.strip_prefix("agent-")?;
                Some(SessionFile {
                    path: path.to_path_buf(),
                    source: SourceKind::ClaudeCode,
                    session_id: session_id(SourceKind::ClaudeCode, session),
                    agent_id: Some(agent.to_string()),
                })
            }
            _ => None,
        };
    }
    if let Some(root) = &roots.codex
        && path.starts_with(root)
    {
        let stem = path.file_stem()?.to_str()?;
        // rollout-2025-10-01T09-30-00-<uuid>: the uuid is the last 36 characters.
        let id = if stem.len() > 36 && stem.is_char_boundary(stem.len() - 36) {
            &stem[stem.len() - 36..]
        } else {
            stem
        };
        return Some(SessionFile {
            path: path.to_path_buf(),
            source: SourceKind::Codex,
            session_id: session_id(SourceKind::Codex, id),
            agent_id: None,
        });
    }
    None
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() && depth > 0 {
            walk(&path, depth - 1, out);
        } else if ft.is_file() && path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
}

/// What Flightlog found at one log directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RootState {
    /// No directory configured, or none at the path.
    Missing,
    /// The directory exists but can't be listed.
    Unreadable {
        error: String,
    },
    Found {
        files: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RootStatus {
    pub source: SourceKind,
    pub path: Option<String>,
    pub status: RootState,
}

/// Says, for each source, whether its directory exists, can be read and
/// holds session logs. The app shows this when there are no sessions.
pub fn root_status(roots: &Roots) -> Vec<RootStatus> {
    [
        (SourceKind::ClaudeCode, &roots.claude),
        (SourceKind::Codex, &roots.codex),
    ]
    .into_iter()
    .map(|(source, path)| {
        let status = match path {
            None => RootState::Missing,
            Some(p) => match fs::read_dir(p) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => RootState::Missing,
                Err(e) => RootState::Unreadable {
                    error: e.to_string(),
                },
                Ok(_) => {
                    let one = Roots {
                        claude: (source == SourceKind::ClaudeCode).then(|| p.clone()),
                        codex: (source == SourceKind::Codex).then(|| p.clone()),
                    };
                    RootState::Found {
                        files: crate::source::sat_u32(discover(&one).len()),
                    }
                }
            },
        };
        RootStatus {
            source,
            path: path.as_deref().map(tilde),
            status,
        }
    })
    .collect()
}

/// A path for display, with the home directory shortened to `~`.
pub fn tilde(path: &Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Lists every session log under the roots. Main session files come before
/// subagent files: a session must exist before its subagents are added.
pub fn discover(roots: &Roots) -> Vec<SessionFile> {
    let mut paths = Vec::new();
    for (kind, root) in roots.existing() {
        // Claude nests at most four levels: project/session/subagents/agent.jsonl.
        // Codex nests by date: YYYY/MM/DD/rollout.jsonl.
        let depth = match kind {
            SourceKind::ClaudeCode => 3,
            SourceKind::Codex => 4,
        };
        walk(root, depth, &mut paths);
    }
    let mut files: Vec<SessionFile> = paths.iter().filter_map(|p| classify(roots, p)).collect();
    files.sort_by(|a, b| (a.agent_id.is_some(), &a.path).cmp(&(b.agent_id.is_some(), &b.path)));
    files
}

/// The folder a log was found under: the Claude projects folder or the
/// Codex sessions folder.
fn log_root(source: SourceKind, subagent: bool, path: &Path) -> Option<&Path> {
    match source {
        // project/session.jsonl, or project/session/subagents/agent.jsonl.
        SourceKind::ClaudeCode => path.ancestors().nth(if subagent { 4 } else { 2 }),
        // YYYY/MM/DD/rollout.jsonl.
        SourceKind::Codex => {
            let mut dir = path.parent()?;
            for _ in 0..3 {
                let dated = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                if !dated {
                    break;
                }
                dir = dir.parent()?;
            }
            Some(dir)
        }
    }
}

/// Whether a log is gone: the file is not found while the folder it was
/// found under can be read. A log under a folder that is missing or can't
/// be read, such as on a drive that isn't mounted, is not gone.
pub fn log_is_gone(source: SourceKind, subagent: bool, path: &Path) -> bool {
    let root_readable = log_root(source, subagent, path).is_some_and(|r| fs::read_dir(r).is_ok());
    root_readable
        && matches!(fs::metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Where the index lives unless `FLIGHTLOG_DB` says otherwise. The CLI and
/// the app share it. Fails when the system has no data directory and
/// `FLIGHTLOG_DB` is unset.
pub fn default_db_path() -> std::io::Result<PathBuf> {
    if let Some(p) = std::env::var_os("FLIGHTLOG_DB") {
        return Ok(PathBuf::from(p));
    }
    // Local, not Roaming, on Windows: the index is a cache of local logs.
    dirs::data_local_dir()
        .map(|d| d.join("flightlog").join("index.db"))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no data directory for the index; set FLIGHTLOG_DB",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_lives_in_the_local_data_directory() {
        if std::env::var_os("FLIGHTLOG_DB").is_some() {
            return;
        }
        let expected = dirs::data_local_dir()
            .unwrap()
            .join("flightlog")
            .join("index.db");
        assert_eq!(default_db_path().unwrap(), expected);
    }

    #[test]
    fn classifies_claude_and_codex_paths() {
        let roots = Roots {
            claude: Some("/c".into()),
            codex: Some("/x".into()),
        };
        let main = classify(&roots, Path::new("/c/proj/abc.jsonl")).unwrap();
        assert_eq!(main.session_id, "claude_code:abc");
        assert_eq!(main.agent_id, None);
        let sub = classify(&roots, Path::new("/c/proj/abc/subagents/agent-a1.jsonl")).unwrap();
        assert_eq!(sub.session_id, "claude_code:abc");
        assert_eq!(sub.agent_id.as_deref(), Some("a1"));
        assert!(classify(&roots, Path::new("/c/proj/abc/tool-results/x.jsonl")).is_none());
        assert!(classify(&roots, Path::new("/c/proj/memory/notes.md")).is_none());
        let cx = classify(
            &roots,
            Path::new("/x/2026/11/30/rollout-2026-11-30T09-00-00-0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b.jsonl"),
        )
        .unwrap();
        assert_eq!(cx.session_id, "codex:0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b");
    }

    #[cfg(unix)]
    #[test]
    fn canonical_roots_recognise_real_paths_behind_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        let project = real.join("proj");
        fs::create_dir_all(&project).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let file = fs::canonicalize(&project).unwrap().join("s1.jsonl");

        let roots = Roots {
            claude: Some(link),
            codex: None,
        };
        assert!(
            classify(&roots, &file).is_none(),
            "the symlinked root misses the real path"
        );
        assert!(classify(&roots.canonicalized(), &file).is_some());
    }

    #[test]
    fn root_status_reports_missing_unreadable_and_found() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        let project = claude.join("-home-dev-x");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("s1.jsonl"), "{}\n").unwrap();
        fs::write(project.join("s2.jsonl"), "{}\n").unwrap();
        let roots = Roots {
            claude: Some(claude.clone()),
            codex: Some(dir.path().join("nope")),
        };
        let st = root_status(&roots);
        assert_eq!(st[0].status, RootState::Found { files: 2 });
        assert_eq!(st[1].status, RootState::Missing);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&claude, fs::Permissions::from_mode(0o000)).unwrap();
            let st = root_status(&roots);
            // Root can read anything. Check only when the lock took effect.
            if fs::read_dir(&claude).is_err() {
                assert!(matches!(st[0].status, RootState::Unreadable { .. }));
            }
            fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}
