//! `flightlog`: index, search and export AI coding agent sessions.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use flightlog_core::discover::{Roots, default_db_path, discover};
use flightlog_core::fs_private;
use flightlog_core::index::{Index, MARK_CLOSE, MARK_OPEN};
use flightlog_synth as synth;

/// `println!` that returns an error instead of panicking when standard
/// output is closed, as in `flightlog stats | head`.
macro_rules! outln {
    ($($arg:tt)*) => {
        writeln!(std::io::stdout(), $($arg)*)?
    };
}

/// `print!` that returns an error when standard output is closed.
macro_rules! out {
    ($($arg:tt)*) => {
        write!(std::io::stdout(), $($arg)*)?
    };
}

#[derive(Parser)]
#[command(
    name = "flightlog",
    version,
    about = "A flight recorder for AI coding agents"
)]
struct Cli {
    /// The index database. Defaults to the shared index the app uses.
    #[arg(long, global = true, env = "FLIGHTLOG_DB")]
    db: Option<PathBuf>,
    /// The Claude Code projects directory. Defaults to ~/.claude/projects.
    #[arg(long, global = true, env = "FLIGHTLOG_CLAUDE_DIR")]
    claude_dir: Option<PathBuf>,
    /// The Codex sessions directory. Defaults to ~/.codex/sessions.
    #[arg(long, global = true, env = "FLIGHTLOG_CODEX_DIR")]
    codex_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Read new log lines into the index. Only bytes added since the last run are read.
    Index,
    /// Search prompts, replies, tool calls and output across every session.
    Search {
        query: Vec<String>,
        #[arg(long, default_value_t = 20)]
        limit: u32,
        /// Show secrets instead of masking them.
        #[arg(long)]
        reveal: bool,
    },
    /// Show counts for the index, including unknown event types.
    Stats {
        #[arg(long)]
        json: bool,
        /// Limit the cost estimate to the last N days, today included.
        #[arg(long)]
        days: Option<u32>,
    },
    /// Export one session as Markdown. The id can be a unique prefix.
    Export {
        session: String,
        /// Show secrets instead of masking them.
        #[arg(long)]
        reveal: bool,
        /// Write to a file instead of standard output.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Delete one session from the index. The id can be a unique prefix.
    /// A log that still exists is read again only once it grows.
    Delete { session: String },
    /// Delete every session whose log files are gone.
    Prune {
        /// List the sessions without deleting them.
        #[arg(long)]
        dry_run: bool,
    },
    /// Write synthetic demo sessions to a directory.
    Demo {
        dir: PathBuf,
        #[arg(long, default_value_t = 30)]
        days: u32,
        #[arg(long, default_value_t = 7)]
        seed: u64,
        /// Append one live session to the demo, a line at a time.
        #[arg(long)]
        live: bool,
        /// Milliseconds between lines in live mode.
        #[arg(long, default_value_t = 400)]
        interval: u64,
        /// In live mode, write this many lines at once before slowing down.
        #[arg(long, default_value_t = 0)]
        prefill: usize,
        /// In live mode, the session id to use instead of a random one.
        #[arg(long)]
        session_id: Option<String>,
    },
}

impl Cli {
    fn roots(&self) -> Roots {
        let mut roots = Roots::from_env();
        if let Some(d) = &self.claude_dir {
            roots.claude = Some(d.clone());
        }
        if let Some(d) = &self.codex_dir {
            roots.codex = Some(d.clone());
        }
        roots.canonicalized()
    }

    async fn open(&self) -> anyhow::Result<Index> {
        let path = match &self.db {
            Some(p) => p.clone(),
            None => default_db_path()?,
        };
        Index::open(&path)
            .await
            .with_context(|| format!("opening the index at {}", path.display()))
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,sqlx=error".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let result = run(&cli).await;
    // A reader that stopped early, such as `head`, is not an error.
    match result {
        Err(e) if is_broken_pipe(&e) => Ok(()),
        other => other,
    }
}

fn is_broken_pipe(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe)
    })
}

async fn run(cli: &Cli) -> anyhow::Result<()> {
    match &cli.command {
        Command::Index => index(cli).await,
        Command::Search {
            query,
            limit,
            reveal,
        } => search(cli, &query.join(" "), *limit, *reveal).await,
        Command::Stats { json, days } => stats(cli, *json, *days).await,
        Command::Export {
            session,
            reveal,
            output,
        } => export(cli, session, *reveal, output.as_ref()).await,
        Command::Delete { session } => delete(cli, session).await,
        Command::Prune { dry_run } => prune(cli, *dry_run).await,
        Command::Demo {
            dir,
            days,
            seed,
            live,
            interval,
            prefill,
            session_id,
        } => {
            if *live {
                demo_live(dir, *seed, *interval, *prefill, session_id.clone()).await
            } else {
                demo(dir, *days, *seed)
            }
        }
    }
}

async fn index(cli: &Cli) -> anyhow::Result<()> {
    let roots = cli.roots();
    if roots.existing().is_empty() {
        bail!("no log directories found. Set --claude-dir or --codex-dir");
    }
    let index = cli.open().await?;
    let files = discover(&roots);
    let started = Instant::now();
    let mut last_print = Instant::now();
    let report = index
        .ingest_all(&files, |done, all| {
            if last_print.elapsed() > Duration::from_millis(500) || done == all {
                eprint!("\rIndexing {done}/{all} files");
                let _ = std::io::stderr().flush();
                last_print = Instant::now();
            }
        })
        .await?;
    eprintln!();
    let stats = index.stats().await?;
    outln!(
        "Read {} files in {:.1}s: {} new events. The index holds {} sessions and {} events.",
        files.len(),
        started.elapsed().as_secs_f64(),
        report.new_events,
        stats.sessions,
        stats.events
    );
    if !report.skipped.is_empty() {
        bail!(
            "{} of {} files could not be read",
            report.skipped.len(),
            files.len()
        );
    }
    Ok(())
}

/// Drops control characters other than newline and tab. Text from a log
/// can't move the cursor, set the window title or run other terminal codes.
/// Bidi controls and invisible format characters go too, so text can't be
/// reordered or hidden on screen.
fn terminal_safe(text: &str) -> String {
    text.chars()
        .filter(|&c| c == '\n' || c == '\t' || !(c.is_control() || is_format(c)))
        .collect()
}

/// Bidi controls, zero-width characters and other invisible format characters.
fn is_format(c: char) -> bool {
    matches!(c,
        '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}')
}

async fn search(cli: &Cli, query: &str, limit: u32, reveal: bool) -> anyhow::Result<()> {
    let index = cli.open().await?;
    let results = index.search_results(query, limit, reveal).await?;
    if results.hits.is_empty() {
        outln!("No matches.");
    }
    let shown = results.hits.len();
    for h in results.hits {
        let snippet = terminal_safe(&h.snippet)
            .replace(MARK_OPEN, "\x1b[1m")
            .replace(MARK_CLOSE, "\x1b[0m");
        let when =
            h.ts.and_then(chrono::DateTime::from_timestamp_millis)
                .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_default();
        let more = match h.more {
            0 => String::new(),
            n => format!("  (+{n} more in this session)"),
        };
        let head = terminal_safe(&format!(
            "{when}  {}  {}#{}  [{}]{more}",
            h.project, h.session_id, h.seq, h.label
        ));
        outln!("{head}\n    {snippet}");
    }
    if u32::try_from(shown).unwrap_or(u32::MAX) < results.sessions {
        outln!(
            "Showing {shown} of {} matching sessions. Use --limit to see more.",
            results.sessions
        );
    }
    Ok(())
}

/// Local midnight at the start of a range of the last `days` days, today
/// included. Days are stepped on the calendar: a clock change doesn't
/// shift the start. `None` for 0, which means all time.
fn range_start<Tz: chrono::TimeZone>(days: u32, now: chrono::DateTime<Tz>) -> Option<i64> {
    let back = days.checked_sub(1)?;
    let tz = now.timezone();
    let day = now
        .date_naive()
        .checked_sub_days(chrono::Days::new(u64::from(back)))?;
    let midnight = day.and_hms_opt(0, 0, 0)?.and_local_timezone(tz.clone());
    // A clock change at midnight can skip it; the day then starts at the
    // first instant that exists.
    let start = midnight
        .earliest()
        .or_else(|| day.and_hms_opt(1, 0, 0)?.and_local_timezone(tz).earliest())?;
    Some(start.timestamp_millis())
}

async fn stats(cli: &Cli, json: bool, days: Option<u32>) -> anyhow::Result<()> {
    let index = cli.open().await?;
    let s = index.stats().await?;
    if json {
        outln!("{}", serde_json::to_string_pretty(&s)?);
        return Ok(());
    }
    outln!("Sessions         {}", s.sessions);
    outln!("Log files        {}", s.files);
    outln!("Lines read       {}", s.lines);
    outln!("Events stored    {}", s.events);
    outln!(
        "Lines ignored    {} (known types with nothing to show)",
        s.ignored_lines
    );
    outln!("Lines malformed  {}", s.malformed_lines);
    let unknown: i64 = s.unknown.iter().map(|(_, n)| n).sum();
    outln!("Lines unknown    {unknown}");
    for (t, n) in &s.unknown {
        outln!("  {:<40} {n}", terminal_safe(t));
    }
    outln!("Format versions");
    for (v, n) in &s.format_versions {
        outln!("  {:<40} {n}", terminal_safe(v));
    }
    let since = days.and_then(|d| range_start(d, chrono::Local::now()));
    let usage = index.usage_report(since).await?;
    let span = match days {
        Some(1) => ", today".to_string(),
        Some(d) if d > 1 => format!(", last {d} days"),
        _ => String::new(),
    };
    outln!(
        "Estimated cost   ${:.2} (prices as of {}{span}; cache hit share {:.0}%)",
        usage.totals.cost_usd,
        usage.prices_as_of,
        usage.cache_hit_share * 100.0
    );
    Ok(())
}

async fn export(
    cli: &Cli,
    session: &str,
    reveal: bool,
    output: Option<&PathBuf>,
) -> anyhow::Result<()> {
    let index = cli.open().await?;
    let id = resolve_session(&index, session).await?;
    let md = flightlog_core::export::export_markdown(&index, &id, reveal).await?;
    match output {
        Some(path) => fs_private::write(path, md.as_bytes())
            .with_context(|| format!("writing {}", path.display()))?,
        None => out!("{}", terminal_safe(&md)),
    }
    Ok(())
}

async fn delete(cli: &Cli, session: &str) -> anyhow::Result<()> {
    let index = cli.open().await?;
    let id = resolve_session(&index, session).await?;
    let title = index.session(&id, false).await?.title;
    let counts = index.delete_session(&id).await?;
    outln!(
        "Deleted {id} ({}): {} events.",
        terminal_safe(&title),
        counts.events
    );
    close(&index).await
}

/// Closes the index after a delete, and says when deleted text is still
/// on disk.
async fn close(index: &Index) -> anyhow::Result<()> {
    if !index.close().await? {
        eprintln!(
            "Another process was reading the index, so its write-ahead log may still hold \
             deleted text. It is cleared the next time the index is opened."
        );
    }
    Ok(())
}

async fn prune(cli: &Cli, dry_run: bool) -> anyhow::Result<()> {
    let index = cli.open().await?;
    let ids = index.sessions_with_missing_logs().await?;
    if ids.is_empty() {
        outln!("Every session still has its log files.");
        return Ok(());
    }
    for id in &ids {
        let title = index.session(id, false).await?.title;
        outln!("{id}  {}", terminal_safe(&title));
    }
    let n = ids.len();
    let sessions = if n == 1 { "session" } else { "sessions" };
    if dry_run {
        outln!("Would delete {n} {sessions} whose logs are gone.");
        return Ok(());
    }
    let counts = index.delete_sessions_with_missing_logs().await?;
    outln!(
        "Deleted {} {sessions} whose logs are gone: {} events.",
        counts.sessions,
        counts.events
    );
    close(&index).await
}

/// The one session whose id, or whose id after the `source:` part, starts
/// with `prefix`.
async fn resolve_session(index: &Index, prefix: &str) -> anyhow::Result<String> {
    let ids = index.session_ids_with_prefix(prefix).await?;
    match ids.as_slice() {
        [one] => Ok(one.clone()),
        [] => bail!("no session matches {prefix}"),
        many => bail!(
            "{} sessions match {prefix}. Use more characters",
            many.len()
        ),
    }
}

fn demo(dir: &Path, days: u32, seed: u64) -> anyhow::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    let n = synth::write_demo(dir, now, days, seed)?;
    outln!("Wrote {n} synthetic sessions to {}", dir.display());
    Ok(())
}

/// Appends one session to the demo a line at a time, as an agent would.
async fn demo_live(
    dir: &Path,
    seed: u64,
    interval: u64,
    prefill: usize,
    session_id: Option<String>,
) -> anyhow::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    let live = synth::live_demo_session(seed, now, session_id);
    let path = dir.join(&live.path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    outln!("Appending {} lines to {}", live.lines.len(), path.display());
    for (i, line) in live.lines.iter().enumerate() {
        writeln!(file, "{line}")?;
        file.flush()?;
        if i >= prefill {
            tokio::time::sleep(Duration::from_millis(interval)).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_safe_drops_control_codes_but_keeps_layout() {
        let text = "a\x1b]0;title\x07b\x1b[2Jc\u{9b}31md\r\n\te\u{7f}";
        assert_eq!(terminal_safe(text), "a]0;titleb[2Jc31md\n\te");
        assert_eq!(
            terminal_safe("caf\u{e9} \u{E000}hit\u{E001}"),
            "caf\u{e9} \u{E000}hit\u{E001}"
        );
    }

    #[test]
    fn terminal_safe_drops_bidi_and_invisible_characters() {
        let text =
            "a\u{202E}b\u{2066}c\u{2069}d\u{200B}e\u{200D}f\u{FEFF}g\u{2060}h\u{AD}i\u{61C}j";
        assert_eq!(terminal_safe(text), "abcdefghij");
    }

    #[test]
    fn ranges_start_at_local_midnight() {
        use chrono::{Local, TimeZone, Timelike};
        let now = Local.with_ymd_and_hms(2026, 3, 10, 15, 30, 0).unwrap();
        assert_eq!(range_start(0, now), None);
        let today = Local
            .timestamp_millis_opt(range_start(1, now).unwrap())
            .unwrap();
        assert_eq!(
            (today.date_naive(), today.hour(), today.minute()),
            (now.date_naive(), 0, 0)
        );
        let week = Local
            .timestamp_millis_opt(range_start(7, now).unwrap())
            .unwrap();
        assert_eq!(week.date_naive().to_string(), "2026-03-04");
        assert_eq!((week.hour(), week.minute()), (0, 0));
    }

    /// UTC-3 until 2026-09-06 03:00 UTC, then UTC-2: that day's local
    /// midnight to 1:00 doesn't exist.
    #[derive(Clone, Copy, Debug)]
    struct SkipsMidnight;

    impl SkipsMidnight {
        fn change() -> chrono::NaiveDateTime {
            chrono::NaiveDate::from_ymd_opt(2026, 9, 6)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
        }
        fn offset(after: bool) -> chrono::FixedOffset {
            chrono::FixedOffset::west_opt(if after { 2 } else { 3 } * 3600).unwrap()
        }
    }

    impl chrono::TimeZone for SkipsMidnight {
        type Offset = chrono::FixedOffset;
        fn from_offset(_: &chrono::FixedOffset) -> Self {
            SkipsMidnight
        }
        fn offset_from_local_date(
            &self,
            local: &chrono::NaiveDate,
        ) -> chrono::LocalResult<chrono::FixedOffset> {
            chrono::LocalResult::Single(Self::offset(*local >= Self::change().date()))
        }
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::LocalResult<chrono::FixedOffset> {
            let change = Self::change();
            if *local < change {
                chrono::LocalResult::Single(Self::offset(false))
            } else if *local < change + chrono::Duration::hours(1) {
                chrono::LocalResult::None
            } else {
                chrono::LocalResult::Single(Self::offset(true))
            }
        }
        fn offset_from_utc_date(&self, utc: &chrono::NaiveDate) -> chrono::FixedOffset {
            Self::offset(*utc > Self::change().date())
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> chrono::FixedOffset {
            Self::offset(*utc >= Self::change() + chrono::Duration::hours(3))
        }
    }

    #[test]
    fn a_day_whose_midnight_is_skipped_starts_at_one() {
        use chrono::TimeZone;
        let now = SkipsMidnight
            .with_ymd_and_hms(2026, 9, 6, 15, 0, 0)
            .unwrap();
        let one_am = chrono::Utc.with_ymd_and_hms(2026, 9, 6, 3, 0, 0).unwrap();
        assert_eq!(range_start(1, now), Some(one_am.timestamp_millis()));
        let day_before = chrono::Utc.with_ymd_and_hms(2026, 9, 5, 3, 0, 0).unwrap();
        assert_eq!(range_start(2, now), Some(day_before.timestamp_millis()));
    }

    #[tokio::test]
    async fn export_finds_a_session_older_than_the_session_list_shows() {
        let dir = std::env::temp_dir().join(format!("flightlog-cli-prefix-{}", std::process::id()));
        let project = dir.join("claude").join("-home-dev-app");
        std::fs::create_dir_all(&project).unwrap();
        for i in 0..2001u32 {
            let id = format!("{i:08x}-0000-4000-8000-000000000000");
            let line = serde_json::json!({
                "type": "user", "sessionId": id, "uuid": format!("u{i}"),
                "timestamp": chrono::DateTime::from_timestamp(1_700_000_000 + i64::from(i) * 60, 0)
                    .unwrap()
                    .to_rfc3339(),
                "message": {"role": "user", "content": "hi"}
            });
            std::fs::write(project.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
        }
        let index = Index::in_memory().await.unwrap();
        index
            .ingest_all(&discover(&Roots::under(&dir)), |_, _| {})
            .await
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        let oldest = "claude_code:00000000-0000-4000-8000-000000000000";
        assert_eq!(resolve_session(&index, "00000000").await.unwrap(), oldest);
        assert_eq!(resolve_session(&index, oldest).await.unwrap(), oldest);
        let many = resolve_session(&index, "000006").await.unwrap_err();
        assert_eq!(
            many.to_string(),
            "256 sessions match 000006. Use more characters"
        );
        let none = resolve_session(&index, "zzz").await.unwrap_err();
        assert_eq!(none.to_string(), "no session matches zzz");
    }

    #[tokio::test]
    async fn delete_and_prune_remove_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("claude").join("-home-dev-app");
        std::fs::create_dir_all(&project).unwrap();
        for id in ["aaaa1111", "bbbb2222", "cccc3333"] {
            let line = serde_json::json!({
                "type": "user", "sessionId": id, "uuid": format!("u-{id}"),
                "timestamp": "2026-01-15T10:00:00Z",
                "message": {"role": "user", "content": format!("prompt {id}")}
            });
            std::fs::write(project.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
        }
        let db = dir.path().join("index.db");
        let cli = Cli::parse_from([
            "flightlog",
            "--db",
            db.to_str().unwrap(),
            "--claude-dir",
            dir.path().join("claude").to_str().unwrap(),
            "--codex-dir",
            dir.path().join("none").to_str().unwrap(),
            "index",
        ]);
        index(&cli).await.unwrap();
        let count = || async {
            let index = cli.open().await.unwrap();
            index.stats().await.unwrap().sessions
        };
        assert_eq!(count().await, 3);

        delete(&cli, "aaaa").await.unwrap();
        assert_eq!(count().await, 2);
        assert!(delete(&cli, "aaaa").await.is_err());

        std::fs::remove_file(project.join("bbbb2222.jsonl")).unwrap();
        prune(&cli, true).await.unwrap();
        assert_eq!(count().await, 2, "a dry run deletes nothing");
        prune(&cli, false).await.unwrap();
        let index = cli.open().await.unwrap();
        assert_eq!(
            index.session_ids_with_prefix("").await.unwrap(),
            ["claude_code:cccc3333"]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn index_fails_when_it_skips_a_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("claude").join("-home-dev-app");
        std::fs::create_dir_all(&project).unwrap();
        for id in ["aaaa1111", "bbbb2222"] {
            let line = serde_json::json!({
                "type": "user", "sessionId": id, "uuid": format!("u-{id}"),
                "timestamp": "2026-01-15T10:00:00Z",
                "message": {"role": "user", "content": format!("prompt {id}")}
            });
            std::fs::write(project.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
        }
        let locked = project.join("bbbb2222.jsonl");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root can read anything. Check only when the lock took effect.
        if std::fs::read(&locked).is_ok() {
            return;
        }
        let db = dir.path().join("index.db");
        let cli = Cli::parse_from([
            "flightlog",
            "--db",
            db.to_str().unwrap(),
            "--claude-dir",
            dir.path().join("claude").to_str().unwrap(),
            "--codex-dir",
            dir.path().join("none").to_str().unwrap(),
            "index",
        ]);
        let err = index(&cli).await.unwrap_err();
        assert_eq!(err.to_string(), "1 of 2 files could not be read");
        assert_eq!(cli.open().await.unwrap().stats().await.unwrap().sessions, 1);
    }

    #[cfg(unix)]
    #[test]
    fn exports_are_written_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("flightlog-cli-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.md");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        fs_private::write(&path, b"new").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
