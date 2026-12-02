//! Scripted sessions for three made-up open-source projects:
//!
//! - `quillmark`, a Markdown renderer in Rust, worked on with Claude Code.
//! - `harbor-ui`, a SvelteKit dashboard, worked on with Claude Code.
//! - `pebble-kv`, a key-value store in Go, worked on with Codex.

use super::{Rng, Step};

pub(crate) struct Project {
    pub(crate) name: &'static str,
    pub(crate) cwd: &'static str,
    pub(crate) branch: &'static str,
    pub(crate) codex: bool,
    pub(crate) models: &'static [&'static str],
    pub(crate) scenarios: &'static [fn(&mut Rng) -> Vec<Step>],
    /// For each scenario, text swaps that turn it into a second, distinct
    /// task: a different title, files, tests and failure.
    pub(crate) variants: &'static [&'static [(&'static str, &'static str)]],
}

pub(crate) static PROJECTS: [Project; 3] = [
    Project {
        name: "quillmark",
        cwd: "/Users/dev/code/quillmark",
        branch: "main",
        codex: false,
        models: &["claude-opus-5-5", "claude-opus-5-5", "claude-sonnet-5-5"],
        scenarios: &[
            quill_footnotes,
            quill_empty_heading,
            quill_perf,
            quill_tables,
            quill_upgrade,
        ],
        variants: &[
            &[
                (
                    "Add footnote support to the parser",
                    "Add task list items to the parser",
                ),
                (
                    "Add support for footnotes to the parser: `[^1]` references in text and `[^1]: ...` definitions at the end.",
                    "Add task list items to the parser: `- [ ]` and `- [x]` should render as checkboxes.",
                ),
                (
                    "footnotes::renders_a_reference_and_definition",
                    "tasks::renders_checked_and_unchecked_items",
                ),
                ("tests/footnotes.rs", "tests/tasks.rs"),
                (
                    "renders_a_reference_and_definition",
                    "renders_checked_and_unchecked_items",
                ),
                ("FootnoteRef", "TaskItem"),
                ("FootnoteDef", "TaskList"),
                ("footnote_ref", "task_item"),
                ("footnote", "task item"),
                ("Footnotes now work.", "Task lists now work."),
                (
                    "A footnote reference starts with `[^`",
                    "A task item starts with `[ ]` or `[x]`",
                ),
            ],
            &[
                (
                    "Fix panic on an empty heading",
                    "Fix panic on a table row with no cells",
                ),
                (
                    "a heading with no text, a bare `#` on its own line",
                    "a table row with no cells, a bare `||` on its own line",
                ),
                (
                    "tests/fixtures/empty-heading.md",
                    "tests/fixtures/empty-row.md",
                ),
                ("src/block.rs:41:38", "src/table.rs:57:21"),
                (
                    "byte index 2 is out of range of `#`",
                    "index out of bounds: the len is 0 but the index is 0",
                ),
                (
                    "bare_hash_is_an_empty_heading",
                    "empty_row_renders_no_cells",
                ),
                ("a bare `#`", "a bare `||`"),
                ("cargo test --test regressions", "cargo test table::tests"),
                (
                    "`#` gives an empty `<h1></h1>`",
                    "`||` gives an empty `<tr></tr>`",
                ),
            ],
            &[
                (
                    "Speed up rendering of large files",
                    "Find what slows down watch mode",
                ),
                (
                    "Rendering the 4 MB spec fixture takes over a second. Profile it and make it faster.",
                    "Watch mode takes a second to re-render after each save. Profile it and make it faster.",
                ),
                ("render/large_spec", "watch/rerender"),
            ],
            &[
                (
                    "Align table columns from the delimiter row",
                    "Parse escaped pipes inside table cells",
                ),
                (
                    "Tables ignore alignment colons like `:---:`. Read the alignment from the delimiter row and emit `style=\"text-align\"` on cells.",
                    "A `\\|` inside a table cell splits the cell. Treat an escaped pipe as text.",
                ),
                ("table::tests::center", "table::tests::escaped_pipe"),
                ("table::tests::right", "table::tests::pipe_in_code_span"),
            ],
            &[
                (
                    "Upgrade the unicode-segmentation dependency",
                    "Upgrade the syntax highlighter",
                ),
                (
                    "Bump unicode-segmentation to the latest release and fix anything that breaks.",
                    "Bump syntect to the latest release and fix anything that breaks.",
                ),
                (
                    "unicode-segmentation v1.11.0 -> v1.12.0",
                    "syntect v5.2.0 -> v5.3.0",
                ),
                ("unicode-segmentation", "syntect"),
                ("fn slugify", "fn highlight"),
                (
                    "src/slug.rs:9:pub fn slugify(text: &str) -> String {",
                    "src/highlight.rs:14:pub fn highlight(code: &str, lang: &str) -> String {",
                ),
            ],
        ],
    },
    Project {
        name: "harbor-ui",
        cwd: "/Users/dev/code/harbor-ui",
        branch: "feat/theme",
        codex: false,
        models: &["claude-sonnet-5-5", "claude-opus-5-5"],
        scenarios: &[
            harbor_dark_mode,
            harbor_login_test,
            harbor_release_notes,
            harbor_pagination,
            harbor_snapshot_flake,
        ],
        variants: &[
            &[
                ("Add a dark mode toggle", "Add a high-contrast theme"),
                (
                    "Add dark mode. Follow the system setting by default, with a toggle in the header that overrides it and is remembered.",
                    "Add a high-contrast theme for the map views, switched from the header and remembered.",
                ),
                ("ThemeToggle", "ContrastToggle"),
                (
                    "Dark mode follows the system by default.",
                    "The high-contrast theme is off by default.",
                ),
            ],
            &[
                ("Fix the failing login test", "Fix the failing signup test"),
                (
                    "The login test fails on my machine but passes in CI. Find out why.",
                    "The signup test fails on my machine but passes in CI. Find out why.",
                ),
                ("src/routes/login", "src/routes/signup"),
                ("login.test.ts", "signup.test.ts"),
                (
                    "redirects to the vessel list after sign-in",
                    "creates the account and opens onboarding",
                ),
            ],
            &[("Draft release notes for", "Write the changelog entry for")],
            &[
                ("Paginate the vessel list", "Paginate the port calls table"),
                (
                    "The vessel list renders all 4,000 vessels at once",
                    "The port calls table renders all 12,000 rows at once",
                ),
                ("src/routes/vessels", "src/routes/port-calls"),
                ("/api/vessels", "/api/port-calls"),
                ("vessels per page", "port calls per page"),
            ],
            &[
                (
                    "Fix the flaky map snapshot test",
                    "Fix the flaky tide chart test",
                ),
                (
                    "MapView.test.ts fails about once a day in CI with a snapshot diff in the tile URLs.",
                    "TideChart.test.ts fails about once a day in CI with a snapshot diff in the axis labels.",
                ),
                ("src/lib/MapView.test.ts", "src/lib/TideChart.test.ts"),
                ("MapView", "TideChart"),
            ],
        ],
    },
    Project {
        name: "pebble-kv",
        cwd: "/Users/dev/code/pebble-kv",
        branch: "main",
        codex: true,
        models: &["gpt-5-codex"],
        scenarios: &[
            pebble_ttl,
            pebble_flaky,
            pebble_metrics,
            pebble_typed_errors,
        ],
        variants: &[
            &[
                (
                    "Add an optional TTL to Put. Expired keys should read as missing, and compaction should drop them.",
                    "Let Put take an expiry time. Keys past it read as missing, and compaction drops them.",
                ),
                ("ttl_test.go", "expiry_test.go"),
                ("TestPutWithTTLExpires", "TestPutWithExpiryTime"),
            ],
            &[
                (
                    "TestCompactionKeepsLatest fails about one run in ten. Find the race.",
                    "TestSnapshotSeesOneVersion fails now and then under load. Find the race.",
                ),
                ("TestCompactionKeepsLatest", "TestSnapshotSeesOneVersion"),
                ("compaction/compactor.go", "snapshot/snapshot.go"),
                ("./compaction/", "./snapshot/"),
            ],
            &[(
                "Expose Prometheus metrics on",
                "Count requests per operation and serve them on",
            )],
            &[(
                "Get returns a bare bool for missing keys. Return ErrNotFound instead, so callers can tell a miss from a closed store.",
                "Delete reports success for keys that don't exist. Return ErrNotFound, so callers can tell.",
            )],
        ],
    },
];

fn bash(cmd: &str, out: &str, err: bool, ms: u64) -> Step {
    Step::Bash {
        cmd: cmd.into(),
        out: out.into(),
        err,
        ms,
    }
}

fn read(path: &str, body: &str) -> Step {
    Step::Read {
        path: path.into(),
        body: body.into(),
    }
}

fn edit(path: &str, old: &str, new: &str) -> Step {
    Step::Edit {
        path: path.into(),
        old: old.into(),
        new: new.into(),
    }
}

fn write(path: &str, body: &str) -> Step {
    Step::Write {
        path: path.into(),
        body: body.into(),
    }
}

fn cargo_ok(rng: &mut Rng, base: u64) -> String {
    let n = base + rng.range(0, 6);
    format!(
        "   Compiling quillmark v0.7.2 (/Users/dev/code/quillmark)\n    Finished `test` profile [unoptimized + debuginfo] target(s) in {:.2}s\n     Running unittests src/lib.rs (target/debug/deps/quillmark-3c1f0a9e2b7d4c11)\n\nrunning {n} tests\ntest result: ok. {n} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s\n\n   Doc-tests quillmark\n\nrunning 4 tests\ntest result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.31s\n",
        rng.range(180, 900) as f64 / 100.0
    )
}

const INLINE_RS: &str = r#"use crate::ast::Node;

/// Parses inline syntax: emphasis, code spans and links.
pub(crate) fn parse_inline(text: &str) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(['*', '`', '[']) {
        if i > 0 {
            nodes.push(Node::Text(rest[..i].to_string()));
        }
        let (node, len) = match rest.as_bytes()[i] {
            b'*' => emphasis(&rest[i..]),
            b'`' => code_span(&rest[i..]),
            _ => link(&rest[i..]),
        };
        nodes.push(node);
        rest = &rest[i + len..];
    }
    if !rest.is_empty() {
        nodes.push(Node::Text(rest.to_string()));
    }
    nodes
}
"#;

const AST_RS: &str = r#"/// A node in the document tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Node {
    Heading { level: u8, children: Vec<Node> },
    Paragraph(Vec<Node>),
    Text(String),
    Emphasis(Vec<Node>),
    Code(String),
    Link { href: String, children: Vec<Node> },
}
"#;

const RENDER_RS: &str = r#"use crate::ast::Node;

pub(crate) fn render(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        render_node(node, &mut out);
    }
    out
}

fn render_node(node: &Node, out: &mut String) {
    match node {
        Node::Heading { level, children } => {
            out.push_str(&format!("<h{level}>"));
            children.iter().for_each(|c| render_node(c, out));
            out.push_str(&format!("</h{level}>\n"));
        }
        Node::Text(t) => out.push_str(&escape(t)),
        _ => {}
    }
}
"#;

fn quill_footnotes(rng: &mut Rng) -> Vec<Step> {
    let failing = rng.range(30, 40);
    vec![
        Step::Title("Add footnote support to the parser".into()),
        Step::Prompt("Add support for footnotes to the parser: `[^1]` references in text and `[^1]: ...` definitions at the end. Keep the existing tests green and add tests for the new syntax.".into()),
        Step::Think("I need to know how inline parsing is structured before adding a new inline node. A subagent can map the parser while I read the AST.".into()),
        Step::Agent {
            desc: "Map the inline parser".into(),
            prompt: "Find where inline syntax is parsed in this repo and how a new inline node would be added. Report file paths and the dispatch point.".into(),
            steps: vec![
                Step::Grep {
                    pattern: "fn parse_inline".into(),
                    out: "src/inline.rs:4:pub fn parse_inline(text: &str) -> Vec<Node> {\nsrc/block.rs:88:        let children = parse_inline(line);".into(),
                },
                read("src/inline.rs", INLINE_RS),
                Step::Grep {
                    pattern: "Node::Link".into(),
                    out: "src/inline.rs:61:    (Node::Link { href, children }, end + 1)\nsrc/render.rs:29:        Node::Link { href, children } => {".into(),
                },
            ],
            result: "Inline parsing lives in `src/inline.rs`. `parse_inline` scans for `*`, `` ` `` and `[` and dispatches on the byte. A footnote reference starts with `[^`, so it fits in the `[` branch before `link()`. Rendering is a match in `src/render.rs`.".into(),
        },
        read("src/ast.rs", AST_RS),
        edit(
            "src/ast.rs",
            "    Link { href: String, children: Vec<Node> },\n}",
            "    Link { href: String, children: Vec<Node> },\n    FootnoteRef(String),\n    FootnoteDef { label: String, children: Vec<Node> },\n}",
        ),
        edit(
            "src/inline.rs",
            "            _ => link(&rest[i..]),",
            "            b'[' if rest[i..].starts_with(\"[^\") => footnote_ref(&rest[i..]),\n            _ => link(&rest[i..]),",
        ),
        write(
            "tests/footnotes.rs",
            "use quillmark::render_str;\n\n#[test]\nfn renders_a_reference_and_definition() {\n    let html = render_str(\"Text[^1]\\n\\n[^1]: The note.\");\n    assert!(html.contains(\"<sup id=\\\"fnref-1\\\">\"));\n    assert!(html.contains(\"<li id=\\\"fn-1\\\">The note.</li>\"));\n}\n\n#[test]\nfn unknown_label_stays_literal() {\n    assert_eq!(render_str(\"a[^x]\"), \"<p>a[^x]</p>\\n\");\n}\n",
        ),
        bash(
            "cargo test",
            &format!(
                "   Compiling quillmark v0.7.2 (/Users/dev/code/quillmark)\nerror[E0004]: non-exhaustive patterns: `&Node::FootnoteRef(_)` and `&Node::FootnoteDef {{ .. }}` not covered\n  --> src/render.rs:12:11\n   |\n12 |     match node {{\n   |           ^^^^ patterns not covered\n\nrunning {failing} tests\ntest footnotes::renders_a_reference_and_definition ... FAILED\ntest result: FAILED. {} passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n",
                failing - 1
            ),
            true,
            rng.range(4000, 9000),
        ),
        Step::Think("The renderer's match is missing the two new variants. References render as a superscript link, and definitions collect into a list at the end.".into()),
        read("src/render.rs", RENDER_RS),
        edit(
            "src/render.rs",
            "        Node::Text(t) => out.push_str(&escape(t)),",
            "        Node::Text(t) => out.push_str(&escape(t)),\n        Node::FootnoteRef(label) => {\n            out.push_str(&format!(\"<sup id=\\\"fnref-{label}\\\"><a href=\\\"#fn-{label}\\\">{label}</a></sup>\"));\n        }\n        Node::FootnoteDef { label, children } => {\n            out.push_str(&format!(\"<li id=\\\"fn-{label}\\\">\"));\n            children.iter().for_each(|c| render_node(c, out));\n            out.push_str(\"</li>\\n\");\n        }",
        ),
        bash(
            "cargo test",
            &cargo_ok(rng, failing),
            false,
            rng.range(5000, 11_000),
        ),
        Step::Say("Footnotes now work. `[^label]` parses to `Node::FootnoteRef` and `[^label]: text` to `Node::FootnoteDef`. The renderer outputs a superscript link and a list item with a matching id. I added two tests in `tests/footnotes.rs`, and the full suite passes.".into()),
        Step::EndTurn,
    ]
}

fn quill_empty_heading(rng: &mut Rng) -> Vec<Step> {
    vec![
        Step::Title("Fix panic on an empty heading".into()),
        Step::Prompt("quillmark panics on a heading with no text, a bare `#` on its own line. Fix it.".into()),
        bash(
            "cargo run -q -- tests/fixtures/empty-heading.md",
            "thread 'main' panicked at src/block.rs:41:38:\nbyte index 2 is out of range of `#`\nnote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace",
            true,
            rng.range(1200, 3000),
        ),
        read(
            "src/block.rs",
            "fn heading(line: &str) -> Option<Node> {\n    let level = line.bytes().take_while(|b| *b == b'#').count();\n    if level == 0 || level > 6 {\n        return None;\n    }\n    let text = &line[level + 1..];\n    Some(Node::Heading { level: level as u8, children: parse_inline(text) })\n}\n",
        ),
        Step::Think("`&line[level + 1..]` assumes a space after the hashes. For a bare `#`, level is 1 and the slice starts past the end.".into()),
        edit(
            "src/block.rs",
            "    let text = &line[level + 1..];",
            "    let text = line[level..].trim_start();",
        ),
        bash(
            "cargo test",
            &cargo_ok(rng, 31),
            false,
            rng.range(4000, 9000),
        ),
        Step::Say("Fixed. The heading parser sliced one byte past the hashes, assuming a space. It now trims the rest of the line, so `#` gives an empty `<h1></h1>`.".into()),
        Step::EndTurn,
        Step::Prompt("Add a regression test for it.".into()),
        write(
            "tests/regressions.rs",
            "use quillmark::render_str;\n\n#[test]\nfn bare_hash_is_an_empty_heading() {\n    assert_eq!(render_str(\"#\"), \"<h1></h1>\\n\");\n}\n",
        ),
        bash(
            "cargo test --test regressions",
            "running 1 test\ntest bare_hash_is_an_empty_heading ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
            false,
            rng.range(2000, 5000),
        ),
        Step::Say("Added `tests/regressions.rs` with a test for a bare `#`. It passes.".into()),
        Step::EndTurn,
    ]
}

fn quill_perf(rng: &mut Rng) -> Vec<Step> {
    vec![
        Step::Title("Speed up rendering of large files".into()),
        Step::Prompt("Rendering the 4 MB spec fixture takes over a second. Profile it and make it faster.".into()),
        bash(
            "cargo bench --bench render -- large",
            "render/large_spec     time:   [1.1824 s 1.1902 s 1.1987 s]\n                       thrpt:  [3.3370 MiB/s 3.3608 MiB/s 3.3831 MiB/s]",
            false,
            rng.range(40_000, 70_000),
        ),
        Step::Think("`render_node` calls `format!` for every tag and `escape` allocates a new String per text node. Writing into the output buffer directly should remove most allocations.".into()),
        read("src/render.rs", RENDER_RS),
        edit(
            "src/render.rs",
            "    let mut out = String::new();",
            "    let mut out = String::with_capacity(nodes.len() * 64);",
        ),
        bash(
            "cargo bench --bench render -- large",
            "render/large_spec     time:   [1.0410 s 1.0466 s 1.0529 s]\n                       change: [-12.6% -12.1% -11.5%] (p = 0.00 < 0.05)\n                       Performance has improved.",
            false,
            rng.range(40_000, 70_000),
        ),
        Step::Think("Pre-sizing helped a little. The bigger cost is `escape`. I'll rewrite it to push into the buffer.".into()),
        Step::Interrupt,
        Step::Prompt("Stop there and revert the change. I want to keep the renderer simple until 1.0.".into()),
        bash(
            "git checkout -- src/render.rs && git status --short",
            "",
            false,
            300,
        ),
        Step::Say("Reverted `src/render.rs`. For later: pre-sizing the buffer saved 12%, and `escape` allocating per text node is the next biggest cost.".into()),
        Step::EndTurn,
    ]
}

fn quill_tables(rng: &mut Rng) -> Vec<Step> {
    let passed = rng.range(38, 44);
    vec![
        Step::Title("Align table columns from the delimiter row".into()),
        Step::Prompt("Tables ignore alignment colons like `:---:`. Read the alignment from the delimiter row and emit `style=\"text-align\"` on cells.".into()),
        Step::Grep {
            pattern: "fn table".into(),
            out: "src/block.rs:120:fn table(lines: &[&str]) -> Option<Node> {".into(),
        },
        read(
            "src/table.rs",
            "pub fn delimiter(row: &str) -> Option<usize> {\n    let cells: Vec<&str> = row.trim_matches('|').split('|').collect();\n    if cells.iter().all(|c| c.trim().chars().all(|ch| ch == '-')) {\n        Some(cells.len())\n    } else {\n        None\n    }\n}\n",
        ),
        edit(
            "src/table.rs",
            "pub fn delimiter(row: &str) -> Option<usize> {\n    let cells: Vec<&str> = row.trim_matches('|').split('|').collect();\n    if cells.iter().all(|c| c.trim().chars().all(|ch| ch == '-')) {\n        Some(cells.len())\n    } else {\n        None\n    }\n}",
            "#[derive(Debug, Clone, Copy, PartialEq)]\npub enum Align { None, Left, Center, Right }\n\npub fn delimiter(row: &str) -> Option<Vec<Align>> {\n    row.trim_matches('|')\n        .split('|')\n        .map(|c| {\n            let c = c.trim();\n            if c.is_empty() || !c.trim_matches(':').chars().all(|ch| ch == '-') {\n                return None;\n            }\n            Some(match (c.starts_with(':'), c.ends_with(':')) {\n                (true, true) => Align::Center,\n                (true, false) => Align::Left,\n                (false, true) => Align::Right,\n                (false, false) => Align::None,\n            })\n        })\n        .collect()\n}",
        ),
        bash(
            "cargo test table",
            &format!(
                "running 6 tests\ntest table::tests::center ... ok\ntest table::tests::right ... ok\ntest result: ok. {passed} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
            ),
            false,
            rng.range(3000, 7000),
        ),
        Step::Say("Table cells now carry `style=\"text-align:...\"` from the delimiter row. `delimiter()` returns one `Align` per column and rejects rows with anything but dashes and colons.".into()),
        Step::EndTurn,
    ]
}

fn quill_upgrade(rng: &mut Rng) -> Vec<Step> {
    vec![
        Step::Title("Upgrade the unicode-segmentation dependency".into()),
        Step::Prompt("Bump unicode-segmentation to the latest release and fix anything that breaks.".into()),
        bash(
            "cargo update -p unicode-segmentation && cargo build",
            "    Updating crates.io index\n     Locking 1 package to latest compatible version\n    Updating unicode-segmentation v1.11.0 -> v1.12.0\n   Compiling quillmark v0.7.2 (/Users/dev/code/quillmark)\n    Finished `dev` profile [unoptimized + debuginfo] target(s) in 6.12s",
            false,
            rng.range(6000, 12_000),
        ),
        bash(
            "cargo test",
            &cargo_ok(rng, 34),
            false,
            rng.range(5000, 9000),
        ),
        Step::Think("Tests pass. The changelog for 1.12 mentions grapheme changes, so heading slugs with emoji may differ. I'll check the slug tests.".into()),
        Step::Grep {
            pattern: "fn slugify".into(),
            out: "src/slug.rs:9:pub fn slugify(text: &str) -> String {".into(),
        },
        Step::ApiError("API Error: 529 Overloaded. The service is temporarily overloaded, so the request was not completed.".into()),
    ]
}

const APP_CSS: &str = ":root {\n  --bg: #ffffff;\n  --fg: #1d2330;\n  --muted: #5b6475;\n  --accent: #2f6fde;\n}\n\nbody {\n  background: var(--bg);\n  color: var(--fg);\n  font-family: system-ui, sans-serif;\n}\n";

fn harbor_dark_mode(rng: &mut Rng) -> Vec<Step> {
    let total = rng.range(52, 60);
    vec![
        Step::Title("Add a dark mode toggle".into()),
        Step::Prompt("Add dark mode. Follow the system setting by default, with a toggle in the header that overrides it and is remembered.".into()),
        read("src/app.css", APP_CSS),
        edit(
            "src/app.css",
            "  --accent: #2f6fde;\n}",
            "  --accent: #2f6fde;\n}\n\n@media (prefers-color-scheme: dark) {\n  :root:not([data-theme='light']) {\n    --bg: #12151c;\n    --fg: #e4e7ee;\n    --muted: #98a1b3;\n    --accent: #6d9cf0;\n  }\n}\n\n:root[data-theme='dark'] {\n  --bg: #12151c;\n  --fg: #e4e7ee;\n  --muted: #98a1b3;\n  --accent: #6d9cf0;\n}",
        ),
        write(
            "src/lib/ThemeToggle.svelte",
            "<script lang=\"ts\">\n  type Theme = 'system' | 'light' | 'dark';\n  let theme = $state<Theme>((localStorage.getItem('theme') as Theme) ?? 'system');\n\n  $effect(() => {\n    if (theme === 'system') delete document.documentElement.dataset.theme;\n    else document.documentElement.dataset.theme = theme;\n    localStorage.setItem('theme', theme);\n  });\n</script>\n\n<select bind:value={theme} aria-label=\"Theme\">\n  <option value=\"system\">System</option>\n  <option value=\"light\">Light</option>\n  <option value=\"dark\">Dark</option>\n</select>\n",
        ),
        bash(
            "npx vitest run",
            &format!(
                " RUN  v4.0.8 /Users/dev/code/harbor-ui\n\n ✓ src/lib/ThemeToggle.test.ts (3 tests) 41ms\n ✓ src/lib/vessels.test.ts (18 tests) 112ms\n\n Test Files  9 passed (9)\n      Tests  {total} passed ({total})\n   Duration  2.41s\n"
            ),
            false,
            rng.range(3000, 6000),
        ),
        Step::Say("Dark mode follows the system by default. `ThemeToggle.svelte` in the header sets `data-theme` on the root element and stores the choice in localStorage. Colors are tokens in `app.css`, so components needed no change.".into()),
        Step::EndTurn,
    ]
}

fn harbor_login_test(rng: &mut Rng) -> Vec<Step> {
    // Fake credentials, generated at run time, for the demo to show redaction.
    let stripe = rng.token(&["sk", "_test_"].concat(), 24);
    let aws = rng.token("AKIA", 16).to_uppercase();
    let db_pw = rng.token("", 14);
    let env = format!(
        "# Local development settings\nPUBLIC_API_BASE_URL=https://api.staging.harbor.example\nDATABASE_URL=postgres://harbor:{db_pw}@localhost:5432/harbor\nSTRIPE_SECRET_KEY={stripe}\nAWS_ACCESS_KEY_ID={aws}\nSESSION_COOKIE_NAME=harbor_session\n"
    );
    vec![
        Step::Title("Fix the failing login test".into()),
        Step::Prompt("The login test fails on my machine but passes in CI. Find out why.".into()),
        bash(
            "npx vitest run src/routes/login",
            " RUN  v4.0.8 /Users/dev/code/harbor-ui\n\n ❯ src/routes/login/login.test.ts (7 tests | 1 failed) 388ms\n   × redirects to the vessel list after sign-in 204ms\n     → expected 'https://api.staging.harbor.example/session' to be 'http://localhost:4010/session'\n\n Test Files  1 failed (1)\n      Tests  1 failed | 6 passed (7)\n",
            true,
            rng.range(2500, 5000),
        ),
        Step::Think("The test expects the mock server on port 4010, but the request went to staging. The base URL comes from the environment, so a local .env file probably overrides it.".into()),
        read(".env", &env),
        read(
            "src/lib/api.ts",
            "import { env } from '$env/dynamic/public';\n\nexport const baseUrl = env.PUBLIC_API_BASE_URL ?? 'http://localhost:4010';\n",
        ),
        edit(
            "src/lib/api.ts",
            "export const baseUrl = env.PUBLIC_API_BASE_URL ?? 'http://localhost:4010';",
            "export const baseUrl =\n  import.meta.env.MODE === 'test' ? 'http://localhost:4010' : (env.PUBLIC_API_BASE_URL ?? 'http://localhost:4010');",
        ),
        bash(
            "npx vitest run src/routes/login",
            " RUN  v4.0.8 /Users/dev/code/harbor-ui\n\n ✓ src/routes/login/login.test.ts (7 tests) 301ms\n\n Test Files  1 passed (1)\n      Tests  7 passed (7)\n",
            false,
            rng.range(2500, 5000),
        ),
        Step::Say("Your local `.env` sets `PUBLIC_API_BASE_URL` to staging, and CI has no `.env`, so only your machine sent requests to staging. Tests now always use the mock server on port 4010. You may also want to remove the staging URL from `.env`.".into()),
        Step::EndTurn,
    ]
}

fn harbor_release_notes(rng: &mut Rng) -> Vec<Step> {
    let minor = rng.range(8, 13);
    let v = format!("0.{minor}.0");
    let prev = format!("0.{}.0", minor - 1);
    vec![
        Step::Title(format!("Draft release notes for {v}")),
        Step::Prompt(format!(
            "Draft release notes for {v} from the commits since {prev}. Group them into features and fixes."
        )),
        bash(
            &format!("git log --oneline v{prev}..HEAD"),
            "a41c9e2 feat: vessel detail drawer\n93be017 fix: map tiles flicker on zoom\n5d0f3a8 feat: dark mode toggle\n2c7e6b1 fix: timezone offset on ETA column\n0f19d44 chore: bump vite to 8.4",
            false,
            180,
        ),
        write(
            "CHANGELOG.md",
            &format!(
                "## {v}\n\n### Features\n\n- Vessel detail drawer.\n- Dark mode, with a toggle in the header.\n\n### Fixes\n\n- Map tiles no longer flicker on zoom.\n- The ETA column uses the vessel's time zone.\n"
            ),
        ),
        Step::Say(format!(
            "I added a {v} section to `CHANGELOG.md` with two features and two fixes. I left out the Vite bump, since users don't see it."
        )),
        Step::EndTurn,
    ]
}

fn harbor_pagination(rng: &mut Rng) -> Vec<Step> {
    let page = [25, 50, 100][rng.range(0, 3) as usize];
    vec![
        Step::Title("Paginate the vessel list".into()),
        Step::Prompt(format!(
            "The vessel list renders all 4,000 vessels at once and the page stutters. Add pagination with {page} per page and keep the page in the URL."
        )),
        read(
            "src/routes/vessels/+page.ts",
            "export async function load({ fetch }) {\n  const res = await fetch('/api/vessels');\n  return { vessels: await res.json() };\n}\n",
        ),
        edit(
            "src/routes/vessels/+page.ts",
            "export async function load({ fetch }) {\n  const res = await fetch('/api/vessels');\n  return { vessels: await res.json() };\n}",
            &format!(
                "const PAGE_SIZE = {page};\n\nexport async function load({{ fetch, url }}) {{\n  const page = Math.max(1, Number(url.searchParams.get('page') ?? 1));\n  const res = await fetch(`/api/vessels?offset=${{(page - 1) * PAGE_SIZE}}&limit=${{PAGE_SIZE}}`);\n  const {{ items, total }} = await res.json();\n  return {{ vessels: items, page, pages: Math.ceil(total / PAGE_SIZE) }};\n}}"
            ),
        ),
        write(
            "src/lib/Pager.svelte",
            "<script lang=\"ts\">\n  let { page, pages }: { page: number; pages: number } = $props();\n</script>\n\n<nav aria-label=\"Pages\">\n  <a href=\"?page={page - 1}\" aria-disabled={page <= 1}>Previous</a>\n  <span>Page {page} of {pages}</span>\n  <a href=\"?page={page + 1}\" aria-disabled={page >= pages}>Next</a>\n</nav>\n",
        ),
        bash(
            "npx vitest run src/routes/vessels",
            " RUN  v4.0.8 /Users/dev/code/harbor-ui\n\n \u{2713} src/routes/vessels/page.test.ts (5 tests) 88ms\n\n Test Files  1 passed (1)\n      Tests  5 passed (5)\n",
            false,
            rng.range(2500, 5000),
        ),
        Step::Say(format!(
            "The list now loads {page} vessels per page, with `?page=` in the URL so Back and links work. `Pager.svelte` disables Previous and Next at the ends."
        )),
        Step::EndTurn,
    ]
}

fn harbor_snapshot_flake(rng: &mut Rng) -> Vec<Step> {
    vec![
        Step::Title("Fix the flaky map snapshot test".into()),
        Step::Prompt("MapView.test.ts fails about once a day in CI with a snapshot diff in the tile URLs. Make it deterministic.".into()),
        bash(
            "npx vitest run src/lib/MapView.test.ts --repeat=20",
            " \u{00D7} renders the default viewport (repeat 7)\n   - tiles/12/655/1583.png?t=1764012345\n   + tiles/12/655/1583.png?t=1764012346\n\n Test Files  1 failed (1)\n      Tests  1 failed | 19 passed (20)\n",
            true,
            rng.range(6000, 12_000),
        ),
        Step::Think("The tile URL carries a cache-busting timestamp from Date.now(). The snapshot catches it when the second ticks over between renders.".into()),
        read(
            "src/lib/tiles.ts",
            "export const tileUrl = (z: number, x: number, y: number) =>\n  `tiles/${z}/${x}/${y}.png?t=${Math.floor(Date.now() / 1000)}`;\n",
        ),
        edit(
            "src/lib/tiles.ts",
            "export const tileUrl = (z: number, x: number, y: number) =>\n  `tiles/${z}/${x}/${y}.png?t=${Math.floor(Date.now() / 1000)}`;",
            "export const tileUrl = (z: number, x: number, y: number, version = TILE_VERSION) =>\n  `tiles/${z}/${x}/${y}.png?v=${version}`;",
        ),
        bash(
            "npx vitest run src/lib/MapView.test.ts --repeat=20",
            " \u{2713} src/lib/MapView.test.ts (20 tests) 412ms\n\n Test Files  1 passed (1)\n      Tests  20 passed (20)\n",
            false,
            rng.range(6000, 12_000),
        ),
        Step::Say("Tile URLs used the current second as a cache buster, so a render that crossed a second boundary changed the snapshot. They now use the tile set's version, which only changes when the tiles do.".into()),
        Step::EndTurn,
    ]
}

const STORE_GO: &str = "package pebble\n\ntype entry struct {\n\tvalue []byte\n}\n\nfunc (s *Store) Put(key string, value []byte) {\n\ts.mu.Lock()\n\tdefer s.mu.Unlock()\n\ts.data[key] = entry{value: value}\n}\n";

fn pebble_ttl(rng: &mut Rng) -> Vec<Step> {
    let pkgs = rng.range(3, 5);
    let ok: String = (0..pkgs)
        .map(|i| {
            format!(
                "ok  \tgithub.com/example/pebble-kv/{}\t0.{}s\n",
                ["", "wal", "compaction", "server"][i as usize % 4],
                rng.range(10, 90)
            )
        })
        .collect();
    vec![
        Step::Prompt("Add an optional TTL to Put. Expired keys should read as missing, and compaction should drop them.".into()),
        Step::Think("Store an expiry time on each entry. Get checks it, and compaction skips expired entries.".into()),
        read("store.go", STORE_GO),
        edit(
            "store.go",
            "type entry struct {\n\tvalue []byte\n}",
            "type entry struct {\n\tvalue     []byte\n\texpiresAt time.Time\n}\n\nfunc (e entry) expired(now time.Time) bool {\n\treturn !e.expiresAt.IsZero() && now.After(e.expiresAt)\n}",
        ),
        write(
            "ttl_test.go",
            "package pebble\n\nimport (\n\t\"testing\"\n\t\"time\"\n)\n\nfunc TestPutWithTTLExpires(t *testing.T) {\n\ts := newTestStore(t)\n\ts.PutTTL(\"k\", []byte(\"v\"), 10*time.Millisecond)\n\ttime.Sleep(20 * time.Millisecond)\n\tif _, ok := s.Get(\"k\"); ok {\n\t\tt.Fatal(\"expected key to expire\")\n\t}\n}\n",
        ),
        bash("go test ./...", &ok, false, rng.range(3000, 8000)),
        Step::Say("Added `PutTTL(key, value, ttl)`. Entries carry `expiresAt`, `Get` treats expired entries as missing, and compaction drops them. `TestPutWithTTLExpires` covers the read path, and all packages pass.".into()),
        Step::EndTurn,
    ]
}

fn pebble_flaky(rng: &mut Rng) -> Vec<Step> {
    vec![
        Step::Prompt("TestCompactionKeepsLatest fails about one run in ten. Find the race.".into()),
        bash(
            "go test -run TestCompactionKeepsLatest -count=20 -race ./compaction/",
            "==================\nWARNING: DATA RACE\nWrite at 0x00c0001a4010 by goroutine 31:\n  github.com/example/pebble-kv/compaction.(*Compactor).swap()\n      compaction/compactor.go:88 +0x1a4\n--- FAIL: TestCompactionKeepsLatest (0.03s)\n    testing.go:1490: race detected during execution of test\nFAIL\nFAIL\tgithub.com/example/pebble-kv/compaction\t1.902s",
            true,
            rng.range(6000, 12_000),
        ),
        read(
            "compaction/compactor.go",
            "func (c *Compactor) swap(next *segment) {\n\tc.current = next\n}\n",
        ),
        Step::Think("swap writes c.current without the lock that readers take. Writes during compaction can read the old segment after the swap.".into()),
        edit(
            "compaction/compactor.go",
            "func (c *Compactor) swap(next *segment) {\n\tc.current = next\n}",
            "func (c *Compactor) swap(next *segment) {\n\tc.mu.Lock()\n\tdefer c.mu.Unlock()\n\tc.current = next\n}",
        ),
        bash(
            "go test -run TestCompactionKeepsLatest -count=20 -race ./compaction/",
            "ok  \tgithub.com/example/pebble-kv/compaction\t2.418s",
            false,
            rng.range(6000, 12_000),
        ),
        Step::Say("`Compactor.swap` replaced the current segment without holding `c.mu`, which readers lock. I added the lock. The test passed 20 runs in a row under `-race`.".into()),
        Step::EndTurn,
    ]
}

/// A session that the live demo appends step by step. It is longer than
/// the others.
pub(crate) fn live_session(rng: &mut Rng) -> Vec<Step> {
    let commands = [
        ("render", "Render a file to HTML", 3),
        ("watch", "Re-render on every save", 5),
        ("serve", "Serve rendered pages on a local port", 4),
        ("check", "Report broken links and bad syntax", 2),
        ("new", "Start a document from a template", 6),
        ("fmt", "Rewrite Markdown into one style", 3),
        ("stats", "Count words, headings and links", 1),
    ];
    let mut steps = vec![
        Step::Title("Move the CLI to derive-based argument parsing".into()),
        Step::Prompt("Replace the hand-written argument parsing in src/bin with clap's derive API. Keep every flag and its help text, and keep `quillmark --help` output stable.".into()),
        Step::Grep {
            pattern: "std::env::args".into(),
            out: commands
                .iter()
                .map(|(c, _, _)| {
                    format!(
                        "src/bin/{c}.rs:12:    let args: Vec<String> = std::env::args().collect();"
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        },
        Step::Think("Seven subcommands parse their own arguments, and each repeats the --output and --theme flags. One derive struct with a subcommand enum removes the duplication.".into()),
        bash(
            "cargo run -q -- --help > /tmp/help-before.txt",
            "",
            false,
            rng.range(4000, 7000),
        ),
    ];
    for (i, (cmd, about, flags)) in commands.iter().enumerate() {
        let path = format!("src/bin/{cmd}.rs");
        let parse: String = (0..*flags)
            .map(|f| format!("    let flag{f} = args.iter().position(|a| a == \"--opt{f}\").map(|i| args[i + 1].clone());\n"))
            .collect();
        steps.push(read(
            &path,
            &format!("/// {about}.\npub fn run() -> Result<()> {{\n    let args: Vec<String> = std::env::args().collect();\n{parse}    let input = args.get(2).ok_or(Error::Usage)?;\n    execute(input)\n}}\n"),
        ));
        steps.push(edit(
            &path,
            &format!("pub fn run() -> Result<()> {{\n    let args: Vec<String> = std::env::args().collect();\n{parse}    let input = args.get(2).ok_or(Error::Usage)?;"),
            &format!(
                "pub fn run(args: Args) -> Result<()> {{\n    let input = &args.input;{}",
                [
                    "\n    let theme = Theme::load(&args.theme)?;",
                    "\n    let out = Output::open(args.output.as_deref())?;",
                    "\n    log::debug!(\"running {cmd} on {input}\");",
                ]
                .iter()
                .take(i % 4)
                .copied()
                .collect::<String>()
            ),
        ));
        if i == 2 {
            steps.push(Step::Think("`serve` reads --port as a string and parses it by hand. A typed `u16` field lets clap reject bad ports.".into()));
            steps.push(Step::Grep { pattern: "parse::<u16>".into(), out: "src/bin/serve.rs:31:    let port = port.parse::<u16>().map_err(|_| Error::Usage)?;".into() });
        }
        if i == 4 {
            steps.push(bash(
                "cargo check",
                "error[E0433]: failed to resolve: use of undeclared type `Args`\n --> src/bin/new.rs:2:13\nerror: could not compile `quillmark` (bin \"quillmark\") due to 5 previous errors",
                true,
                rng.range(5000, 9000),
            ));
            steps.push(write(
                "src/bin/args.rs",
                "use clap::{Parser, Subcommand};\n\n#[derive(Parser)]\n#[command(name = \"quillmark\", version, about = \"Render Markdown to HTML\")]\npub struct Cli {\n    #[command(subcommand)]\n    pub command: Command,\n}\n\n#[derive(Subcommand)]\npub enum Command {\n    Render(Args),\n    Watch(Args),\n    Serve(Args),\n    Check(Args),\n    New(Args),\n    Fmt(Args),\n    Stats(Args),\n}\n\n#[derive(clap::Args)]\npub struct Args {\n    /// The Markdown file to read.\n    pub input: String,\n    /// Where to write the output. Standard output when missing.\n    #[arg(long)]\n    pub output: Option<String>,\n    /// The theme to render with.\n    #[arg(long, default_value = \"plain\")]\n    pub theme: String,\n}\n",
            ));
        }
    }
    steps.extend([
        bash("cargo check", "    Finished `dev` profile [unoptimized + debuginfo] target(s) in 7.92s", false, rng.range(6000, 9000)),
        bash(
            "cargo test",
            "running 41 tests\ntest cli::tests::help_lists_every_command ... FAILED\ntest result: FAILED. 40 passed; 1 failed; 0 ignored",
            true,
            rng.range(7000, 11_000),
        ),
        Step::Think("The help test compares against the old text, which listed commands in file order. clap sorts them by declaration, so I'll declare them in the old order.".into()),
        bash("cargo test", &cargo_ok(rng, 41), false, rng.range(7000, 11_000)),
        bash("cargo run -q -- --help | diff - /tmp/help-before.txt", "", false, 1200),
        Step::Say("All seven subcommands now take a derived `Args`, parsed once in `src/bin/args.rs`, and `--port` is a typed `u16`. The help output matches the old text, and the tests pass.".into()),
        Step::EndTurn,
    ]);
    steps
}

fn pebble_metrics(rng: &mut Rng) -> Vec<Step> {
    let port = [9090, 9100, 9464][rng.range(0, 3) as usize];
    vec![
        Step::Prompt(format!(
            "Expose Prometheus metrics on :{port}: request counts by operation and compaction duration."
        )),
        read(
            "server/server.go",
            "func (s *Server) handle(op string, fn func() error) error {\n\treturn fn()\n}\n",
        ),
        edit(
            "server/server.go",
            "func (s *Server) handle(op string, fn func() error) error {\n\treturn fn()\n}",
            "func (s *Server) handle(op string, fn func() error) error {\n\trequests.WithLabelValues(op).Inc()\n\treturn fn()\n}",
        ),
        write(
            "server/metrics.go",
            "package server\n\nimport \"github.com/prometheus/client_golang/prometheus\"\n\nvar requests = prometheus.NewCounterVec(\n\tprometheus.CounterOpts{Name: \"pebble_requests_total\", Help: \"Requests by operation.\"},\n\t[]string{\"op\"},\n)\n\nvar compactionSeconds = prometheus.NewHistogram(prometheus.HistogramOpts{\n\tName: \"pebble_compaction_seconds\",\n\tHelp: \"Time spent in each compaction.\",\n})\n",
        ),
        bash(
            "go test ./server/...",
            "ok  \tgithub.com/example/pebble-kv/server\t0.41s",
            false,
            rng.range(3000, 7000),
        ),
        Step::Say(format!(
            "Metrics are served on :{port}/metrics: `pebble_requests_total` by operation, and a `pebble_compaction_seconds` histogram."
        )),
        Step::EndTurn,
    ]
}

fn pebble_typed_errors(rng: &mut Rng) -> Vec<Step> {
    vec![
        Step::Prompt("Get returns a bare bool for missing keys. Return ErrNotFound instead, so callers can tell a miss from a closed store.".into()),
        read(
            "store.go",
            "func (s *Store) Get(key string) ([]byte, bool) {\n\te, ok := s.data[key]\n\treturn e.value, ok\n}\n",
        ),
        edit(
            "store.go",
            "func (s *Store) Get(key string) ([]byte, bool) {\n\te, ok := s.data[key]\n\treturn e.value, ok\n}",
            "var ErrNotFound = errors.New(\"pebble: key not found\")\n\nfunc (s *Store) Get(key string) ([]byte, error) {\n\tif s.closed {\n\t\treturn nil, ErrClosed\n\t}\n\te, ok := s.data[key]\n\tif !ok {\n\t\treturn nil, ErrNotFound\n\t}\n\treturn e.value, nil\n}",
        ),
        bash(
            "go test ./...",
            "# github.com/example/pebble-kv/server\nserver/server.go:41:12: cannot use s.store.Get(key) (value of type error) as bool value in assignment\nFAIL\tgithub.com/example/pebble-kv/server [build failed]",
            true,
            rng.range(2000, 5000),
        ),
        edit(
            "server/server.go",
            "\tv, ok := s.store.Get(key)\n\tif !ok {",
            "\tv, err := s.store.Get(key)\n\tif errors.Is(err, pebble.ErrNotFound) {",
        ),
        bash(
            "go test ./...",
            "ok  \tgithub.com/example/pebble-kv\t0.22s\nok  \tgithub.com/example/pebble-kv/server\t0.38s",
            false,
            rng.range(3000, 6000),
        ),
        Step::Say("`Get` now returns `ErrNotFound` for a missing key and `ErrClosed` after `Close`. I updated the one caller in `server.go`, and all packages pass.".into()),
        Step::EndTurn,
    ]
}
