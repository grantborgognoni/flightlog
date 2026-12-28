# Flightlog

Flightlog is a desktop app that shows you what your AI coding agents did: every prompt, command, test run, file edit and cost from Claude Code and Codex sessions.

It searches millions of events in under a second: 25 to 306 ms for two million on an M3 Max. The macOS download is about 11 MB.

![A session timeline with a failing test run selected](docs/screenshots/readme/timeline.png)

![A live session: new steps appear in the timeline as the agent works](docs/screenshots/readme/live.gif)

## Get started

1. Download the installer for your OS from the [latest release](https://github.com/grantborgognoni/flightlog/releases/latest).
2. Open Flightlog. It finds your Claude Code logs (`~/.claude/projects`) and Codex logs (`~/.codex/sessions`) on its own.

The first scan takes about a minute for a million events.

The builds aren't signed, so your computer asks you to confirm the first launch:

- **macOS:** open Flightlog once. When macOS blocks it, go to **System Settings > Privacy & Security** and choose **Open Anyway**.
- **Windows:** if SmartScreen warns you, choose **More info**, then **Run anyway**.

## Using Flightlog

Pick a session from the list. Each row shows the project, when it ran, the model, tokens, estimated cost, files changed and test results.

![The session list](docs/screenshots/readme/sessions.png)

The session opens on its timeline. Select any step to see the full command, its output or the edit it made. Subagents nest under the step that started them, and failed test runs are marked.

Open **Diffs** to see every file the session changed, in order.

![Every edit in a session, one file after another](docs/screenshots/readme/diffs.png)

**Search** looks through prompts, replies, commands, output and edits across every session, and shows the best match in each.

![Search results for "cargo test"](docs/screenshots/readme/search.png)

**Usage** shows tokens and estimated cost per day, by project and by model. Select a day, project or model to see its sessions.

![Estimated cost per day by model](docs/screenshots/readme/usage.png)

A session that's still running shows each new step within a second, so you can watch the agent work.

Press Cmd+K (Ctrl+K on Windows and Linux) for the command palette, `?` for every shortcut, and `j` and `k` to move through any list.

## Privacy

Everything stays on your machine. Flightlog never uses the network.

Flightlog masks common secret formats (API keys, passwords, tokens, connection strings) on screen by default. Detection is pattern-based, so treat it as a safeguard, not a guarantee. The switch in the sidebar shows the secrets.

![A .env file the agent read, with its secrets masked](docs/screenshots/readme/redaction.png)

Flightlog keeps its own copy of your sessions, so they stay after the agent deletes its old logs. That copy holds the full log text, secrets included, unmasked on disk. You can delete one session, or every session whose logs are gone, from the command palette.

## Build from source

You need Rust 1.100, Node 24 and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm install
npm run tauri dev
```

To try it on demo data instead of your own logs:

```sh
cargo run -p flightlog-cli -- demo ./demo-data
FLIGHTLOG_CLAUDE_DIR=./demo-data/claude \
FLIGHTLOG_CODEX_DIR=./demo-data/codex \
FLIGHTLOG_DB=./demo-data/index.db \
npm run tauri dev
```

The CLI uses the same index. Run it with `cargo run -p flightlog-cli -- <command>`:

- `index`: read new log lines
- `search <words>`: search every session
- `stats`: counts and estimated cost
- `export <id>`: write one session as Markdown
- `delete <id>`: delete one session
- `prune`: delete every session whose logs are gone
- `demo <dir>`: write demo sessions, or add `--live` to write one a line at a time

To reproduce the search and first-scan times, run these on a generated index of about a million events. The first run writes the data and indexes it, which takes a few minutes. For the two million events quoted above, set `SEEDS` to 900 in `crates/core/benches/data/mod.rs` before the first run.

```sh
cargo bench -p flightlog-core --bench search
cargo run --release -p flightlog-core --example first_scan
```

## License

MIT. See [LICENSE](LICENSE).
