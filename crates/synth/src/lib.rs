//! Synthetic session logs, for the demo, the screenshots and the benchmark.
//!
//! The sessions describe made-up open-source projects. They follow the real
//! formats closely enough to exercise every adapter path, including subagents,
//! failing tests, interruptions, ignored line types and secrets to redact.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::SecondsFormat;
use serde_json::{Value, json};
use similar::TextDiff;

use std::io::Result;

/// A fixed "now", in Unix milliseconds, for demo data that must come out
/// the same on every run.
pub const DEMO_EPOCH_MS: i64 = 1_764_000_000_000;

/// A small deterministic random number generator (SplitMix64).
#[derive(Debug, Clone)]
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `lo..hi`.
    pub(crate) fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next_u64() % (hi - lo).max(1)
    }

    pub(crate) fn uuid(&mut self) -> String {
        let a = self.next_u64();
        let b = self.next_u64();
        format!(
            "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
            a >> 32,
            (a >> 16) & 0xffff,
            a & 0xfff,
            0x8000 | (b >> 48) & 0x3fff,
            b & 0xffff_ffff_ffff
        )
    }

    fn id(&mut self, prefix: &str) -> String {
        const ALPHA: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
        let s: String = (0..24)
            .map(|_| ALPHA[(self.next_u64() % ALPHA.len() as u64) as usize] as char)
            .collect();
        format!("{prefix}{s}")
    }

    /// A random token with the given prefix. Used for fake secrets, which are
    /// built at run time so no key-shaped literal lives in the source.
    pub(crate) fn token(&mut self, prefix: &str, len: usize) -> String {
        const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let s: String = (0..len)
            .map(|_| ALPHA[(self.next_u64() % ALPHA.len() as u64) as usize] as char)
            .collect();
        format!("{prefix}{s}")
    }
}

/// One step of a scripted session.
#[derive(Debug, Clone)]
pub(crate) enum Step {
    Prompt(String),
    Think(String),
    Say(String),
    Bash {
        cmd: String,
        out: String,
        err: bool,
        ms: u64,
    },
    Read {
        path: String,
        body: String,
    },
    Grep {
        pattern: String,
        out: String,
    },
    Edit {
        path: String,
        old: String,
        new: String,
    },
    Write {
        path: String,
        body: String,
    },
    Agent {
        desc: String,
        prompt: String,
        steps: Vec<Step>,
        result: String,
    },
    Interrupt,
    /// The model API failed and the turn ended.
    ApiError(String),
    Title(String),
    EndTurn,
}

impl Step {
    /// The same step with `f` applied to every piece of text in it.
    fn map_text(self, f: &dyn Fn(&str) -> String) -> Step {
        match self {
            Step::Prompt(t) => Step::Prompt(f(&t)),
            Step::Think(t) => Step::Think(f(&t)),
            Step::Say(t) => Step::Say(f(&t)),
            Step::Title(t) => Step::Title(f(&t)),
            Step::ApiError(t) => Step::ApiError(f(&t)),
            Step::Bash { cmd, out, err, ms } => Step::Bash {
                cmd: f(&cmd),
                out: f(&out),
                err,
                ms,
            },
            Step::Read { path, body } => Step::Read {
                path: f(&path),
                body: f(&body),
            },
            Step::Grep { pattern, out } => Step::Grep {
                pattern: f(&pattern),
                out: f(&out),
            },
            Step::Edit { path, old, new } => Step::Edit {
                path: f(&path),
                old: f(&old),
                new: f(&new),
            },
            Step::Write { path, body } => Step::Write {
                path: f(&path),
                body: f(&body),
            },
            Step::Agent {
                desc,
                prompt,
                steps,
                result,
            } => Step::Agent {
                desc: f(&desc),
                prompt: f(&prompt),
                steps: steps.into_iter().map(|s| s.map_text(f)).collect(),
                result: f(&result),
            },
            other @ (Step::Interrupt | Step::EndTurn) => other,
        }
    }
}

/// The steps of one scenario, in its first form or its variant.
fn scenario_steps(rng: &mut Rng, project: usize, scenario: usize, variant: usize) -> Vec<Step> {
    let p = &PROJECTS[project];
    let steps = (p.scenarios[scenario])(rng);
    let swaps: &[(&str, &str)] = match (variant, p.variants.get(scenario)) {
        (0, _) | (_, None) => &[],
        (_, Some(swaps)) => swaps,
    };
    let apply = |text: &str| {
        let mut out = text.to_string();
        for (from, to) in swaps {
            out = out.replace(from, to);
        }
        out
    };
    let steps = steps.into_iter().map(|st| st.map_text(&apply)).collect();
    pad(rng, p.name, steps)
}

/// Source files a project's sessions look around in, beyond the ones they edit.
struct Neighbourhood {
    files: &'static [&'static str],
    greps: &'static [&'static str],
    checks: &'static [(&'static str, &'static str)],
    /// Short notes the agent thinks while it looks around.
    notes: &'static [&'static str],
}

fn neighbourhood(project: &str) -> Neighbourhood {
    match project {
        "harbor-ui" => Neighbourhood {
            files: &[
                "src/lib/api.ts",
                "src/lib/format.ts",
                "src/lib/stores/session.ts",
                "src/lib/theme.ts",
                "src/lib/map/tiles.ts",
                "src/lib/map/layers.ts",
                "src/lib/i18n.ts",
                "src/lib/stores/filters.ts",
                "src/lib/time.ts",
                "src/lib/units.ts",
                "src/lib/http.ts",
                "src/lib/stores/user.ts",
                "src/hooks.ts",
                "src/lib/icons.ts",
            ],
            greps: &[
                "export function",
                "fetch(",
                "describe(",
                "writable(",
                "import.meta.env",
                "onMount(",
                "aria-label",
                "TODO",
                "$state(",
                "goto(",
                "localStorage",
                "throw new Error",
            ],
            checks: &[
                (
                    "npm run check",
                    "svelte-check found 0 errors and 0 warnings",
                ),
                ("npm run lint", "All matched files use Prettier code style!"),
            ],
            notes: &[
                "Stores are module singletons, so tests have to reset them between cases.",
                "The API client already retries once on a 502. No need to add another retry here.",
                "Map tiles come from a CDN in production and a fixture server in tests.",
                "Every user-facing string goes through i18n, so new labels need keys.",
            ],
        },
        "pebble-kv" => Neighbourhood {
            files: &[
                "store.go",
                "wal/wal.go",
                "server/http.go",
                "internal/bloom/bloom.go",
                "iterator.go",
                "batch.go",
                "options.go",
                "wal/segment.go",
                "internal/encoding/varint.go",
                "server/grpc.go",
                "manifest.go",
                "internal/cache/lru.go",
                "cmd/pebble/main.go",
                "errors.go",
            ],
            greps: &[
                "func (s *Store)",
                "ErrNotFound",
                "sync.Mutex",
                "t.Run(",
                "context.Context",
                "defer ",
                "atomic.",
                "TODO",
                "errors.Is(",
                "go func(",
                "json:\"",
                "log.Printf",
            ],
            checks: &[("go vet ./...", ""), ("go build ./...", "")],
            notes: &[
                "The store hands out iterators that hold a read lock, so anything here must not block on a writer.",
                "Errors are wrapped with %w everywhere, so callers can match them with errors.Is.",
                "The WAL is fsynced per batch, not per write. A change here shouldn't add a sync.",
                "The HTTP handlers are thin. The logic belongs in the store.",
            ],
        },
        _ => Neighbourhood {
            files: &[
                "src/lib.rs",
                "src/block.rs",
                "src/escape.rs",
                "src/main.rs",
                "src/scanner.rs",
                "tests/common/mod.rs",
                "src/list.rs",
                "src/link.rs",
                "src/heading.rs",
                "src/options.rs",
                "src/error.rs",
                "src/html.rs",
                "src/span.rs",
                "benches/render.rs",
            ],
            greps: &[
                "fn render_node",
                "Node::",
                "pub fn parse",
                "#[test]",
                "impl Display",
                "unwrap()",
                "pub struct",
                "TODO",
                "impl From",
                "#[derive(",
                "Result<",
                "pub(crate)",
            ],
            checks: &[
                (
                    "cargo check",
                    "    Finished `dev` profile [unoptimized + debuginfo] target(s) in 5.84s",
                ),
                (
                    "cargo clippy --all-targets",
                    "    Finished `dev` profile [unoptimized + debuginfo] target(s) in 9.12s",
                ),
            ],
            notes: &[
                "Block parsing runs before inline parsing, so inline changes can't see block structure.",
                "The renderer escapes text in one place, escape.rs, so new nodes should go through it.",
                "Spans carry byte offsets for error messages. New nodes should keep them.",
                "The spec tests in tests/ are the contract. Unit tests sit next to the code.",
            ],
        },
    }
}

/// Every path a step list reads, edits or writes, subagents included.
fn touched(steps: &[Step], out: &mut std::collections::HashSet<String>) {
    for st in steps {
        match st {
            Step::Read { path, .. } | Step::Edit { path, .. } | Step::Write { path, .. } => {
                out.insert(path.clone());
            }
            Step::Agent { steps, .. } => touched(steps, out),
            _ => {}
        }
    }
}

/// Fills a scripted session out to the 40 to 80 steps of a real one: the
/// agent reads around before it edits, searches, and checks its work.
/// Inserted steps never touch a file the script itself reads or edits.
fn pad(rng: &mut Rng, project: &str, steps: Vec<Step>) -> Vec<Step> {
    let n = neighbourhood(project);
    let mut own = std::collections::HashSet::new();
    touched(&steps, &mut own);
    let files: Vec<&str> = n
        .files
        .iter()
        .copied()
        .filter(|f| !own.contains(*f))
        .collect();

    // Read a file before editing it, as an agent does.
    let mut read = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(80);
    for st in steps {
        match &st {
            Step::Read { path, .. } => {
                read.insert(path.clone());
            }
            Step::Edit { path, old, .. } if !read.contains(path) => {
                let before = rng.range(3, 9) as usize;
                let body = format!(
                    "{}{old}\n{}",
                    filler(path, before, 0),
                    filler(path, rng.range(1, 4) as usize, before)
                );
                out.push(Step::Read {
                    path: path.clone(),
                    body,
                });
                read.insert(path.clone());
            }
            _ => {}
        }
        out.push(st);
    }

    let Some(first) = out.iter().position(|s| matches!(s, Step::Prompt(_))) else {
        return out;
    };
    let last = out
        .iter()
        .rposition(|s| matches!(s, Step::Say(_)))
        .unwrap_or(out.len())
        .max(first + 1);
    // Each file is read and each pattern searched once; a check runs at most three times.
    let mut unread = files.clone();
    let mut unsearched: Vec<&str> = n.greps.to_vec();
    let mut checks_left = 3 * n.checks.len();
    let mut unthought: Vec<&str> = n.notes.to_vec();
    let target = rng.range(40, 72) as usize;
    let mut end = last;
    while out.len() < target
        && (!unread.is_empty()
            || !unsearched.is_empty()
            || checks_left > 0
            || !unthought.is_empty())
    {
        let at = rng.range(first as u64 + 1, end as u64 + 1) as usize;
        let step = match rng.range(0, 10) {
            0..=4 if !unread.is_empty() => {
                let f = unread.swap_remove(rng.range(0, unread.len() as u64) as usize);
                Step::Read {
                    path: f.to_string(),
                    body: filler(f, rng.range(2, 7) as usize, rng.range(0, 6) as usize),
                }
            }
            0..=7 if !unsearched.is_empty() => {
                let pattern =
                    unsearched.swap_remove(rng.range(0, unsearched.len() as u64) as usize);
                let hits = (0..rng.range(2, 6))
                    .map(|_| {
                        let f = files[rng.range(0, files.len() as u64) as usize];
                        format!("{f}:{}:{pattern}", rng.range(4, 220))
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Step::Grep {
                    pattern: pattern.to_string(),
                    out: hits,
                }
            }
            _ if checks_left > 0 => {
                checks_left -= 1;
                let (cmd, done) = n.checks[rng.range(0, n.checks.len() as u64) as usize];
                Step::Bash {
                    cmd: cmd.to_string(),
                    out: done.to_string(),
                    err: false,
                    ms: rng.range(6_000, 30_000),
                }
            }
            _ if !unthought.is_empty() => Step::Think(unthought.swap_remove(0).to_string()),
            _ => continue,
        };
        out.insert(at, step);
        end += 1;
    }
    out
}

fn ts(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Plausible surrounding code for a file the demo never showed in full:
/// `count` small functions in the file's language, starting at name `from`.
fn filler(path: &str, count: usize, from: usize) -> String {
    const NAMES: [&str; 12] = [
        "trim_marker",
        "split_cells",
        "read_config",
        "escape_html",
        "normalize",
        "line_width",
        "is_blank",
        "next_token",
        "join_paths",
        "parse_flag",
        "slugify",
        "flush",
    ];
    let ext = path.rsplit('.').next().unwrap_or("");
    (from..from + count)
        .map(|i| {
            let name = NAMES[i % NAMES.len()];
            match ext {
                "rs" => format!("fn {name}(input: &str) -> usize {{\n    input.trim().len()\n}}\n\n"),
                "go" => format!("func {name}(input string) int {{\n\treturn len(strings.TrimSpace(input))\n}}\n\n"),
                "ts" | "js" | "svelte" => format!("export function {name}(input: string): number {{\n  return input.trim().length;\n}}\n\n"),
                _ => format!("# {name}\n\n"),
            }
        })
        .collect()
}

fn structured_patch(old: &str, new: &str) -> Vec<Value> {
    let diff = TextDiff::from_lines(old, new);
    diff.unified_diff()
        .context_radius(3)
        .iter_hunks()
        .map(|h| {
            let ops = h.ops();
            let (old_start, new_start) = ops
                .first()
                .map(|o| (o.old_range().start + 1, o.new_range().start + 1))
                .unwrap_or((1, 1));
            let lines: Vec<String> = h
                .iter_changes()
                .map(|c| {
                    let sign = match c.tag() {
                        similar::ChangeTag::Delete => '-',
                        similar::ChangeTag::Insert => '+',
                        similar::ChangeTag::Equal => ' ',
                    };
                    format!("{sign}{}", c.value().trim_end_matches('\n'))
                })
                .collect();
            json!({"oldStart": old_start, "oldLines": 0, "newStart": new_start, "newLines": 0, "lines": lines})
        })
        .collect()
}

/// Writes Claude Code JSONL.
pub(crate) struct ClaudeWriter {
    pub(crate) session_id: String,
    cwd: String,
    pub(crate) branch: String,
    version: String,
    model: String,
    agent_id: Option<String>,
    pub(crate) t: i64,
    pub(crate) lines: Vec<String>,
    /// Subagent files: (agent id, lines, meta.json).
    subagents: Vec<(String, Vec<String>, Value)>,
    parent: Option<String>,
    context: u64,
    rng: Rng,
    /// Files as the session has seen them, for real line numbers in edits.
    files: std::collections::HashMap<String, String>,
    /// The last step was a prompt or a long command.
    after_long: bool,
}

impl ClaudeWriter {
    pub(crate) fn new(session_id: String, cwd: &str, model: &str, start_ms: i64, rng: Rng) -> Self {
        ClaudeWriter {
            session_id,
            cwd: cwd.to_string(),
            branch: "main".into(),
            version: "2.1.333".into(),
            model: model.to_string(),
            agent_id: None,
            t: start_ms,
            lines: Vec::new(),
            subagents: Vec::new(),
            parent: None,
            context: 64_000,
            rng,
            files: Default::default(),
            after_long: false,
        }
    }

    fn tick(&mut self, lo: u64, hi: u64) {
        self.t += self.rng.range(lo, hi) as i64;
    }

    /// Time the model takes before its next step: seconds, or longer right
    /// after a prompt or a long command, when it has more to read.
    fn model_gap(&mut self) {
        let (lo, hi) = if self.after_long {
            (20_000, 90_000)
        } else {
            (5_000, 40_000)
        };
        self.after_long = false;
        self.tick(lo, hi);
    }

    fn base(&mut self, ty: &str) -> serde_json::Map<String, Value> {
        let uuid = self.rng.uuid();
        let mut m = serde_json::Map::new();
        m.insert("parentUuid".into(), json!(self.parent));
        m.insert("isSidechain".into(), json!(self.agent_id.is_some()));
        m.insert("userType".into(), json!("external"));
        m.insert("cwd".into(), json!(self.cwd));
        m.insert("sessionId".into(), json!(self.session_id));
        m.insert("version".into(), json!(self.version));
        m.insert("gitBranch".into(), json!(self.branch));
        if let Some(a) = &self.agent_id {
            m.insert("agentId".into(), json!(a));
        }
        m.insert("type".into(), json!(ty));
        m.insert("uuid".into(), json!(uuid));
        m.insert("timestamp".into(), json!(ts(self.t)));
        self.parent = Some(uuid);
        m
    }

    fn push(&mut self, m: serde_json::Map<String, Value>) {
        self.lines.push(Value::Object(m).to_string());
    }

    fn noise(&mut self, ty: &str, extra: Value) {
        let mut m = serde_json::Map::new();
        m.insert("type".into(), json!(ty));
        if let Value::Object(e) = extra {
            m.extend(e);
        }
        m.insert("sessionId".into(), json!(self.session_id));
        self.push(m);
    }

    fn usage(&mut self, output_text_len: usize) -> Value {
        let output = (output_text_len as u64 / 4).max(12) + self.rng.range(250, 2200);
        let write = self.rng.range(1500, 9000);
        let read = self.context;
        self.context += write + output;
        json!({
            "input_tokens": self.rng.range(1, 12),
            "cache_creation_input_tokens": write,
            "cache_read_input_tokens": read,
            "cache_creation": {"ephemeral_5m_input_tokens": write, "ephemeral_1h_input_tokens": 0},
            "output_tokens": output,
            "service_tier": "standard"
        })
    }

    fn assistant(&mut self, content: Vec<Value>, text_len: usize, stop: &str) {
        let msg_id = self.rng.id("msg_");
        let req_id = self.rng.id("req_");
        let usage = self.usage(text_len);
        // Like the real format, each content block is its own line, and each
        // line repeats the response's id and usage.
        for block in content {
            let mut m = self.base("assistant");
            m.insert(
                "message".into(),
                json!({
                    "id": msg_id, "type": "message", "role": "assistant", "model": self.model,
                    "content": [block], "stop_reason": stop, "stop_sequence": null, "usage": usage
                }),
            );
            m.insert("requestId".into(), json!(req_id));
            self.push(m);
        }
    }

    fn user_text(&mut self, text: &str) {
        let mut m = self.base("user");
        m.insert("message".into(), json!({"role": "user", "content": text}));
        self.push(m);
    }

    fn tool(
        &mut self,
        name: &str,
        input: Value,
        output: &str,
        is_error: bool,
        ms: u64,
        result: Option<Value>,
    ) -> String {
        let call_id = self.rng.id("toolu_");
        self.model_gap();
        self.assistant(
            vec![json!({"type": "tool_use", "id": call_id, "name": name, "input": input})],
            input.to_string().len(),
            "tool_use",
        );
        self.t += ms as i64;
        self.after_long = ms > 20_000;
        let mut m = self.base("user");
        m.insert(
            "message".into(),
            json!({"role": "user", "content": [{"tool_use_id": call_id, "type": "tool_result", "content": output, "is_error": is_error}]}),
        );
        m.insert(
            "toolUseResult".into(),
            result.unwrap_or_else(|| json!(output)),
        );
        self.push(m);
        call_id
    }

    fn abs(&self, path: &str) -> String {
        if path.starts_with('/') {
            path.to_string()
        } else {
            format!("{}/{}", self.cwd, path)
        }
    }

    pub(crate) fn apply(&mut self, step: &Step) {
        match step {
            Step::Prompt(text) => {
                // The person reads the last reply and types: the one place for minutes.
                self.tick(60_000, 420_000);
                self.after_long = true;
                self.noise("permission-mode", json!({"permissionMode": "default"}));
                self.user_text(text);
                self.noise(
                    "attachment",
                    json!({"attachment": {"type": "date_change", "date": ts(self.t)}}),
                );
            }
            Step::Think(text) => {
                self.model_gap();
                self.assistant(
                    vec![json!({"type": "thinking", "thinking": text, "signature": "sig"})],
                    text.len(),
                    "tool_use",
                );
            }
            Step::Say(text) => {
                self.model_gap();
                self.tick(2_000, 12_000);
                self.assistant(
                    vec![json!({"type": "text", "text": text})],
                    text.len(),
                    "end_turn",
                );
            }
            Step::Bash { cmd, out, err, ms } => {
                let (stdout, stderr) = if *err {
                    ("", out.as_str())
                } else {
                    (out.as_str(), "")
                };
                let shown = if *err {
                    format!("Exit code 1\n{out}")
                } else {
                    out.clone()
                };
                self.tool(
                    "Bash",
                    json!({"command": cmd, "description": "Run command"}),
                    &shown,
                    *err,
                    *ms,
                    Some(json!({"stdout": stdout, "stderr": stderr, "interrupted": false, "isImage": false})),
                );
            }
            Step::Read { path, body } => {
                let abs = self.abs(path);
                self.files.insert(abs.clone(), body.clone());
                let numbered: String = body
                    .lines()
                    .enumerate()
                    .map(|(i, l)| format!("{:>6}\t{l}\n", i + 1))
                    .collect();
                let ms = self.rng.range(20, 120);
                self.tool(
                    "Read",
                    json!({"file_path": abs}),
                    &numbered,
                    false,
                    ms,
                    Some(json!({"type": "text", "file": {"filePath": abs, "content": body, "numLines": body.lines().count()}})),
                );
            }
            Step::Grep { pattern, out } => {
                let ms = self.rng.range(40, 400);
                self.tool(
                    "Grep",
                    json!({"pattern": pattern, "output_mode": "content"}),
                    out,
                    false,
                    ms,
                    None,
                );
            }
            Step::Edit { path, old, new } => {
                let abs = self.abs(path);
                // A file the session never read still has lines around the
                // edit. The diff carries real line numbers.
                let original = match self.files.get(&abs) {
                    Some(f) => f.clone(),
                    None => {
                        let before = self.rng.range(3, 9) as usize;
                        let after = self.rng.range(1, 4) as usize;
                        format!(
                            "{}{old}\n{}",
                            filler(&abs, before, 0),
                            filler(&abs, after, before)
                        )
                    }
                };
                let updated = original.replacen(old.as_str(), new, 1);
                let patch = structured_patch(&original, &updated);
                self.files.insert(abs.clone(), updated);
                let ms = self.rng.range(30, 200);
                self.tool(
                    "Edit",
                    json!({"file_path": abs, "old_string": old, "new_string": new, "replace_all": false}),
                    &format!("The file {abs} has been updated."),
                    false,
                    ms,
                    Some(json!({"filePath": abs, "oldString": old, "newString": new, "originalFile": original,
                                "structuredPatch": patch, "userModified": false, "replaceAll": false})),
                );
            }
            Step::Write { path, body } => {
                let abs = self.abs(path);
                let original = self.files.get(&abs).cloned();
                let (ty, patch) = match &original {
                    Some(o) => ("update", structured_patch(o, body)),
                    None => ("create", Vec::new()),
                };
                self.files.insert(abs.clone(), body.clone());
                let ms = self.rng.range(30, 200);
                self.tool(
                    "Write",
                    json!({"file_path": abs, "content": body}),
                    &format!("File created successfully at: {abs}"),
                    false,
                    ms,
                    Some(json!({"type": ty, "filePath": abs, "content": body, "structuredPatch": patch, "originalFile": original})),
                );
            }
            Step::Agent {
                desc,
                prompt,
                steps,
                result,
            } => {
                let agent_id = format!("{:016x}", self.rng.next_u64());
                let call_id = self.rng.id("toolu_");
                self.tick(1000, 4000);
                self.assistant(
                    vec![json!({"type": "tool_use", "id": call_id, "name": "Agent",
                                "input": {"description": desc, "prompt": prompt, "subagent_type": "Explore"}})],
                    prompt.len(),
                    "tool_use",
                );
                let mut sub = ClaudeWriter::new(
                    self.session_id.clone(),
                    &self.cwd,
                    "claude-haiku-5-5",
                    self.t,
                    self.rng.clone(),
                );
                sub.agent_id = Some(agent_id.clone());
                sub.files = self.files.clone();
                sub.tick(300, 1200);
                sub.user_text(prompt);
                for st in steps {
                    sub.apply(st);
                }
                sub.tick(5000, 20_000);
                sub.assistant(
                    vec![json!({"type": "text", "text": result})],
                    result.len(),
                    "end_turn",
                );
                self.t = sub.t + 400;
                self.rng = sub.rng.clone();
                let meta =
                    json!({"agentType": "Explore", "description": desc, "toolUseId": call_id});
                self.subagents.push((agent_id.clone(), sub.lines, meta));
                let mut m = self.base("user");
                m.insert(
                    "message".into(),
                    json!({"role": "user", "content": [{"tool_use_id": call_id, "type": "tool_result", "content": [{"type": "text", "text": result}]}]}),
                );
                m.insert(
                    "toolUseResult".into(),
                    json!({"status": "completed", "agentId": agent_id, "prompt": prompt, "totalTokens": sub.context}),
                );
                self.push(m);
            }
            Step::Interrupt => {
                self.tick(1000, 5000);
                self.user_text("[Request interrupted by user]");
            }
            Step::ApiError(text) => {
                self.tick(20_000, 90_000);
                let mut m = self.base("assistant");
                m.insert(
                    "message".into(),
                    json!({"id": self.rng.id("msg_"), "type": "message", "role": "assistant", "model": "<synthetic>",
                           "content": [{"type": "text", "text": text}], "stop_reason": "stop_sequence",
                           "usage": {"input_tokens": 0, "output_tokens": 0}}),
                );
                m.insert("isApiErrorMessage".into(), json!(true));
                self.push(m);
            }
            Step::Title(text) => {
                self.noise("ai-title", json!({"aiTitle": text}));
            }
            Step::EndTurn => {
                let mut m = self.base("system");
                m.insert("subtype".into(), json!("turn_duration"));
                m.insert("durationMs".into(), json!(self.rng.range(20_000, 400_000)));
                m.insert("isMeta".into(), json!(false));
                self.push(m);
                let message_id = self.rng.uuid();
                self.noise(
                    "file-history-snapshot",
                    json!({"messageId": message_id, "snapshot": {"trackedFileBackups": {}}}),
                );
            }
        }
    }

    /// Moves the timestamp of every main-session line `ms` earlier.
    pub(crate) fn shift_back(&mut self, ms: i64) {
        for line in &mut self.lines {
            let Ok(mut v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(t) = v
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            else {
                continue;
            };
            v["timestamp"] = json!(ts(t.timestamp_millis() - ms));
            *line = v.to_string();
        }
        self.t -= ms;
    }

    /// Writes the session and its subagents under `project_dir`.
    fn write_to(&self, project_dir: &Path) -> Result<PathBuf> {
        fs::create_dir_all(project_dir)?;
        let main = project_dir.join(format!("{}.jsonl", self.session_id));
        fs::write(&main, self.lines.join("\n") + "\n")?;
        for (id, lines, meta) in &self.subagents {
            let dir = project_dir.join(&self.session_id).join("subagents");
            fs::create_dir_all(&dir)?;
            fs::write(
                dir.join(format!("agent-{id}.jsonl")),
                lines.join("\n") + "\n",
            )?;
            fs::write(dir.join(format!("agent-{id}.meta.json")), meta.to_string())?;
        }
        Ok(main)
    }
}

/// Writes Codex CLI rollout JSONL, in the wrapped layout.
struct CodexWriter {
    session_id: String,
    cwd: String,
    model: String,
    t: i64,
    lines: Vec<String>,
    rng: Rng,
    total_in: u64,
    total_cached: u64,
    total_out: u64,
    context: u64,
    /// The last step was a prompt or a long command.
    after_long: bool,
}

impl CodexWriter {
    /// Time the model takes before its next step: seconds, or longer right
    /// after a prompt or a long command.
    fn model_gap(&mut self) {
        let (lo, hi) = if self.after_long {
            (20_000, 90_000)
        } else {
            (5_000, 40_000)
        };
        self.after_long = false;
        self.t += self.rng.range(lo, hi) as i64;
    }

    fn new(session_id: String, cwd: &str, model: &str, start_ms: i64, rng: Rng) -> Self {
        let mut w = CodexWriter {
            session_id,
            cwd: cwd.to_string(),
            model: model.to_string(),
            t: start_ms,
            lines: Vec::new(),
            rng,
            total_in: 0,
            total_cached: 0,
            total_out: 0,
            context: 9000,
            after_long: false,
        };
        let meta = json!({"id": w.session_id, "timestamp": ts(start_ms), "cwd": w.cwd, "originator": "codex_cli_rs",
                          "cli_version": "0.63.0", "instructions": null, "git": {"branch": "main"}});
        w.line("session_meta", meta);
        w
    }

    fn line(&mut self, ty: &str, payload: Value) {
        self.lines
            .push(json!({"timestamp": ts(self.t), "type": ty, "payload": payload}).to_string());
    }

    fn tokens(&mut self, out_len: usize) {
        let output = (out_len as u64 / 4).max(10) + self.rng.range(250, 2000);
        let fresh = self.rng.range(300, 3000);
        self.total_in += self.context + fresh;
        self.total_cached += self.context;
        self.total_out += output;
        self.context += fresh + output;
        let total = json!({"input_tokens": self.total_in, "cached_input_tokens": self.total_cached,
                           "output_tokens": self.total_out, "reasoning_output_tokens": 0,
                           "total_tokens": self.total_in + self.total_out});
        self.line("event_msg", json!({"type": "token_count", "info": {"total_token_usage": total, "last_token_usage": total}}));
    }

    fn call(&mut self, name: &str, args: Value, output: &str, exit: i32, ms: u64) {
        let call_id = format!("call_{}", self.rng.id(""));
        self.model_gap();
        self.line("response_item", json!({"type": "function_call", "name": name, "arguments": args.to_string(), "call_id": call_id}));
        self.tokens(args.to_string().len());
        self.t += ms as i64;
        self.after_long = ms > 20_000;
        let out = json!({"output": output, "metadata": {"exit_code": exit, "duration_seconds": ms as f64 / 1000.0}});
        self.line(
            "response_item",
            json!({"type": "function_call_output", "call_id": call_id, "output": out.to_string()}),
        );
    }

    fn apply(&mut self, step: &Step) {
        match step {
            Step::Prompt(text) => {
                self.t += self.rng.range(60_000, 420_000) as i64;
                self.after_long = true;
                self.line("turn_context", json!({"cwd": self.cwd, "approval_policy": "on-request", "model": self.model, "summary": "auto"}));
                self.line("response_item", json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]}));
                self.line(
                    "event_msg",
                    json!({"type": "user_message", "message": text}),
                );
            }
            Step::Think(text) => {
                self.model_gap();
                self.line("response_item", json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": text}], "encrypted_content": null}));
            }
            Step::Say(text) => {
                self.model_gap();
                self.t += self.rng.range(2_000, 12_000) as i64;
                self.line("response_item", json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}));
                self.line(
                    "event_msg",
                    json!({"type": "agent_message", "message": text}),
                );
                self.tokens(text.len());
            }
            Step::Bash { cmd, out, err, ms } => {
                self.call("shell", json!({"command": ["bash", "-lc", cmd], "workdir": self.cwd, "timeout_ms": 120_000}), out, i32::from(*err), *ms);
            }
            Step::Read { path, body } => {
                let ms = self.rng.range(20, 90);
                self.call("shell", json!({"command": ["bash", "-lc", format!("sed -n '1,200p' {path}")], "workdir": self.cwd}), body, 0, ms);
            }
            Step::Grep { pattern, out } => {
                let ms = self.rng.range(20, 200);
                self.call(
                    "shell",
                    json!({"command": ["rg", "-n", pattern], "workdir": self.cwd}),
                    out,
                    0,
                    ms,
                );
            }
            Step::Edit { path, old, new } => {
                let minus: String = old.lines().map(|l| format!("-{l}\n")).collect();
                let plus: String = new.lines().map(|l| format!("+{l}\n")).collect();
                let patch = format!(
                    "*** Begin Patch\n*** Update File: {path}\n@@\n{minus}{plus}*** End Patch\n"
                );
                self.patch(&patch);
            }
            Step::Write { path, body } => {
                let plus: String = body.lines().map(|l| format!("+{l}\n")).collect();
                let patch = format!("*** Begin Patch\n*** Add File: {path}\n{plus}*** End Patch\n");
                self.patch(&patch);
            }
            Step::Agent { steps, result, .. } => {
                // Codex has no subagents. The work happens inline.
                for st in steps {
                    self.apply(st);
                }
                self.apply(&Step::Say(result.clone()));
            }
            Step::Interrupt => {
                self.t += self.rng.range(1000, 4000) as i64;
                self.line(
                    "event_msg",
                    json!({"type": "turn_aborted", "reason": "interrupted"}),
                );
            }
            Step::ApiError(text) => {
                self.t += self.rng.range(20_000, 90_000) as i64;
                self.line("event_msg", json!({"type": "error", "message": text}));
            }
            Step::Title(_) => {}
            Step::EndTurn => {
                self.line(
                    "event_msg",
                    json!({"type": "task_complete", "last_agent_message": null}),
                );
            }
        }
    }

    fn patch(&mut self, patch: &str) {
        let call_id = format!("call_{}", self.rng.id(""));
        self.t += self.rng.range(1000, 4000) as i64;
        self.line("response_item", json!({"type": "custom_tool_call", "status": "completed", "call_id": call_id, "name": "apply_patch", "input": patch}));
        self.tokens(patch.len());
        self.t += self.rng.range(30, 200) as i64;
        let out = json!({"output": "Success. Updated the following files:\nM file\n", "metadata": {"exit_code": 0, "duration_seconds": 0.1}});
        self.line("response_item", json!({"type": "custom_tool_call_output", "call_id": call_id, "output": out.to_string()}));
    }

    fn write_to(&self, root: &Path) -> Result<PathBuf> {
        let d = chrono::DateTime::from_timestamp_millis(
            self.lines.first().map(|_| self.start_ms()).unwrap_or(0),
        )
        .unwrap_or_default();
        let dir = root.join(d.format("%Y/%m/%d").to_string());
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!(
            "rollout-{}-{}.jsonl",
            d.format("%Y-%m-%dT%H-%M-%S"),
            self.session_id
        ));
        fs::write(&path, self.lines.join("\n") + "\n")?;
        Ok(path)
    }

    fn start_ms(&self) -> i64 {
        self.lines
            .first()
            .and_then(|l| serde_json::from_str::<Value>(l).ok())
            .and_then(|v| {
                v.get("timestamp")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok())
            .map_or(0, |d| d.timestamp_millis())
    }
}

mod scenarios;
use scenarios::{PROJECTS, live_session};

fn local_midnight(ms: i64) -> i64 {
    use chrono::{Local, TimeZone};
    let Some(t) = Local.timestamp_millis_opt(ms).single() else {
        return ms;
    };
    t.date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| Local.from_local_datetime(&d).single())
        .map_or(ms, |d| d.timestamp_millis())
}

/// Writes a demo data set under `dir`: `dir/claude` and `dir/codex`.
/// Sessions spread over the `days` days before `now_ms`.
pub fn write_demo(dir: &Path, now_ms: i64, days: u32, seed: u64) -> Result<usize> {
    let mut rng = Rng::new(seed);
    let plan = plan_demo(&mut rng, now_ms, days);
    let claude_root = dir.join("claude");
    let codex_root = dir.join("codex");
    for &(start, project, scenario, variant) in &plan {
        let p = &PROJECTS[project];
        let steps = scenario_steps(&mut rng, project, scenario, variant);
        let session_id = rng.uuid();
        let model = p.models[rng.range(0, p.models.len() as u64) as usize];
        if p.codex {
            let mut w = CodexWriter::new(session_id, p.cwd, model, start, rng.clone());
            for st in &steps {
                w.apply(st);
            }
            rng = w.rng.clone();
            w.write_to(&codex_root)?;
        } else {
            let mut w = ClaudeWriter::new(session_id, p.cwd, model, start, rng.clone());
            w.branch = p.branch.to_string();
            for st in &steps {
                w.apply(st);
            }
            rng = w.rng.clone();
            w.write_to(&claude_root.join(p.cwd.replace('/', "-")))?;
        }
    }
    Ok(plan.len())
}

/// Each scenario has this many forms.
const VARIANTS: usize = 2;

/// Picks when each demo session starts and what it runs, as
/// `(start_ms, project, scenario, variant)` sorted by start. Every form of
/// every scenario runs once. No two sessions share a title. The last
/// session is always the first scenario of the first project, which is the
/// one the README screenshots show.
fn plan_demo(rng: &mut Rng, now_ms: i64, days: u32) -> Vec<(i64, usize, usize, usize)> {
    let day_ms: i64 = 86_400_000;
    let span = i64::from(days.max(1));
    let mut plan = Vec::new();
    for (project, p) in PROJECTS.iter().enumerate() {
        for scenario in 0..p.scenarios.len() {
            for variant in 0..VARIANTS {
                // The screenshot session goes last.
                if (project, scenario, variant) == (0, 0, 0) {
                    continue;
                }
                // A working day in the span; weekends are rarer.
                let d = loop {
                    let d = rng.range(0, (span - 1).max(1) as u64) as i64;
                    if d % 7 < 5 || rng.range(0, 4) == 0 {
                        break d;
                    }
                };
                let midnight = local_midnight(now_ms - (span - d) * day_ms);
                let start =
                    midnight + rng.range(9, 17) as i64 * 3_600_000 + rng.range(0, 3_600_000) as i64;
                plan.push((start, project, scenario, variant));
            }
        }
    }
    // The screenshot session ran earlier today.
    plan.push((now_ms - rng.range(2, 4) as i64 * 3_600_000, 0, 0, 0));
    plan.sort_by_key(|p| p.0);
    plan
}

/// A Claude Code session for the live demo, which a caller appends to its log
/// a line at a time.
pub struct LiveSession {
    /// The log's path relative to the demo directory.
    pub path: PathBuf,
    pub lines: Vec<String>,
}

/// The live demo session, timed to end at `now_ms`. `session_id` replaces
/// the random id when given.
pub fn live_demo_session(seed: u64, now_ms: i64, session_id: Option<String>) -> LiveSession {
    let mut rng = Rng::new(seed ^ now_ms as u64);
    let project = &PROJECTS[0];
    let id = session_id.unwrap_or_else(|| rng.uuid());
    let mut w = ClaudeWriter::new(id, project.cwd, "claude-opus-5-5", now_ms, rng.clone());
    w.branch = project.branch.to_string();
    for step in &live_session(&mut rng) {
        w.apply(step);
    }
    w.shift_back(w.t - now_ms);
    LiveSession {
        path: Path::new("claude")
            .join(project.cwd.replace('/', "-"))
            .join(format!("{}.jsonl", w.session_id)),
        lines: w.lines,
    }
}

/// A single Claude Code session with at least `events` content lines, built by
/// repeating the demo scenarios. Used by the benchmark.
pub fn large_claude_session(events: usize, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let p = &PROJECTS[0];
    let mut w = ClaudeWriter::new(
        rng.uuid(),
        p.cwd,
        "claude-opus-5-5",
        DEMO_EPOCH_MS,
        rng.clone(),
    );
    let mut i = 0;
    while w.lines.len() < events {
        let steps = (p.scenarios[i % p.scenarios.len()])(&mut rng);
        for st in &steps {
            // Subagents go to separate files, which the benchmark doesn't read.
            if !matches!(st, Step::Agent { .. }) {
                w.apply(st);
            }
        }
        i += 1;
    }
    let mut out = w.lines.join("\n").into_bytes();
    out.push(b'\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_session_ends_now_and_keeps_a_given_id() {
        let now = DEMO_EPOCH_MS;
        let live = live_demo_session(3, now, Some("live-id".into()));
        assert!(live.lines.len() > 10);
        assert!(
            live.path.ends_with("live-id.jsonl"),
            "{}",
            live.path.display()
        );
        assert!(live.path.starts_with("claude"));
        let last = live
            .lines
            .iter()
            .rev()
            .find_map(|l| {
                let v: Value = serde_json::from_str(l).ok()?;
                let t = v.get("timestamp")?.as_str()?;
                chrono::DateTime::parse_from_rfc3339(t).ok()
            })
            .unwrap();
        assert_eq!(last.timestamp_millis(), now);
        assert!(live.lines.iter().all(|l| l.contains("live-id")));
    }

    #[test]
    fn demo_runs_every_form_once_and_ends_on_the_screenshot_session() {
        let now = DEMO_EPOCH_MS;
        for seed in 0..20 {
            let plan = plan_demo(&mut Rng::new(seed), now, 30);
            let mut seen = std::collections::HashSet::new();
            for &(_, p, s, v) in &plan {
                assert!(seen.insert((p, s, v)), "seed {seed}: ({p}, {s}, {v}) twice");
            }
            assert_eq!(plan.last().map(|p| (p.1, p.2, p.3)), Some((0, 0, 0)));
            assert!(plan.windows(2).all(|w| w[0].0 <= w[1].0));
            assert!(plan.iter().all(|p| p.0 < now));
        }
    }

    #[test]
    fn demo_sessions_have_the_steps_of_a_real_one() {
        for (p, project) in PROJECTS.iter().enumerate() {
            for sc in 0..project.scenarios.len() {
                for v in 0..VARIANTS {
                    let n = scenario_steps(&mut Rng::new(7), p, sc, v).len();
                    assert!(
                        (40..=80).contains(&n),
                        "{} scenario {sc} form {v}: {n} steps",
                        project.name
                    );
                }
            }
        }
    }

    #[test]
    fn demo_titles_are_unique() {
        let mut titles = std::collections::HashMap::new();
        for (p, project) in PROJECTS.iter().enumerate() {
            for sc in 0..project.scenarios.len() {
                for v in 0..VARIANTS {
                    let steps = scenario_steps(&mut Rng::new(1), p, sc, v);
                    let title = steps
                        .iter()
                        .find_map(|st| match st {
                            Step::Title(t) => Some(t.clone()),
                            _ => None,
                        })
                        .or_else(|| {
                            steps.iter().find_map(|st| match st {
                                Step::Prompt(t) => {
                                    Some(flightlog_core::timeline::title_from_prompt(t))
                                }
                                _ => None,
                            })
                        })
                        .unwrap();
                    if let Some(prev) = titles.insert(title.clone(), (p, sc, v)) {
                        panic!("{title:?} is used by {prev:?} and {:?}", (p, sc, v));
                    }
                }
            }
        }
        assert!(titles.len() >= 28, "{}", titles.len());
    }

    #[test]
    fn demo_sessions_have_one_title_each() {
        let dir = tempfile::tempdir().unwrap();
        let n = write_demo(dir.path(), DEMO_EPOCH_MS, 14, 7).unwrap();
        assert!(n >= 10, "{n}");
        let project = dir.path().join("claude").join("-Users-dev-code-quillmark");
        for entry in fs::read_dir(project).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                let text = fs::read_to_string(&path).unwrap();
                assert_eq!(
                    text.matches("\"ai-title\"").count(),
                    1,
                    "{}",
                    path.display()
                );
            }
        }
    }
}
