//! Secret detection and masking.
//!
//! Session logs hold whatever the agent read or ran, which often includes an
//! `.env` file or a token pasted into a prompt. The UI masks likely secrets by
//! default. Detection runs these checks:
//!
//! 1. Known key formats, such as AWS access keys and GitHub tokens.
//! 2. Assignments to names that look secret, such as `DB_PASSWORD=...`, and
//!    the same names in YAML blocks, XML elements and shell `set` commands.
//! 3. Credentials in headers, URLs and command-line flags.
//! 4. Long tokens with high Shannon entropy and mixed character classes.
//!
//! The checks run on the text as written and again on decoded views of it:
//! JSON string escapes undone (repeatedly, for JSON inside JSON), terminal
//! escape sequences removed, and percent-encoding, HTML character references
//! and `\x` escapes undone. A finding in a view maps back to the bytes of the
//! original text it came from.
//!
//! A false positive costs a click on Reveal. A false negative can leak a key
//! into a screenshot. The checks lean toward masking.

use std::ops::Range;
use std::sync::LazyLock;

use regex::{Captures, Match, Regex};

use crate::re;
use crate::source::truncate_chars;

/// Why a span was flagged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    KnownFormat(&'static str),
    Assignment,
    ConnectionString,
    HighEntropy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub range: Range<usize>,
    pub kind: SecretKind,
}

struct Pattern {
    name: &'static str,
    re: Regex,
}

/// Known formats masked whole, with no prefix kept.
const NO_PREFIX: [&str; 4] = [
    "private_key",
    "slack_webhook",
    "discord_webhook",
    "teams_webhook",
];

static KNOWN: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    [
        ("aws_access_key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
        ("github_token", r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{50,})\b"),
        ("anthropic_key", r"\bsk-ant-[A-Za-z0-9_\-]{20,}"),
        ("openai_key", r"\bsk-(?:proj-)?[A-Za-z0-9_\-]{20,}"),
        ("stripe_key", r"\b(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}\b"),
        ("slack_token", r"\bxox[abposr]-[A-Za-z0-9\-]{10,}"),
        ("google_api_key", r"\bAIza[0-9A-Za-z_\-]{35}\b"),
        ("twilio_sid", r"\bAC[0-9a-f]{32}\b"),
        ("jwt", r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}"),
        ("slack_webhook", r"https://hooks\.slack\.com/(?:services|workflows)/[A-Za-z0-9/_\-]+"),
        (
            "discord_webhook",
            r"https://(?:(?:ptb|canary)\.)?discord(?:app)?\.com/api/webhooks/[0-9]+/[A-Za-z0-9_\-]+",
        ),
        ("teams_webhook", r#"https://[A-Za-z0-9.\-]*webhook\.office\.com/[^\s"'<>]+"#),
        (
            "private_key",
            r"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY(?: BLOCK)?-----|\z)",
        ),
    ]
    .into_iter()
    .map(|(name, p)| Pattern { name, re: re(p) })
    .collect()
});

/// A name that holds a word a secret name might use, matched
/// case-insensitively. [`name_kind`] then checks its words.
macro_rules! candidate_name {
    () => {
        r"[A-Z0-9_\-]*(?:SECRET|TOKEN|PASS|PWD|KEY|AUTH|CREDENTIAL)[A-Z0-9_\-]*"
    };
}

/// An assigned value. A JSON-escaped or plain quoted value runs to its closing
/// quote, or to the end of the line when the quote is never closed, as in text
/// cut short. A bare value runs to whitespace, a quote or an escape.
macro_rules! value {
    () => {
        concat!(
            r#"(?:\\"(?P<esc>(?:[^"\\\n]|\\[^"])+)|"(?P<dq>(?:[^"\\\n]|\\[^\n])+)"#,
            r#"|'(?P<sq>[^'\n]+)|(?P<bare>[^\s"'`\\][^\s"`\\]*))"#,
        )
    };
}

/// The name and separator of `NAME=value`, `"name": "value"` or a header such
/// as `X-Api-Key: value`. Quotes around the name may be escaped. The value is
/// read with [`VALUE`] only when the name passes [`name_kind`], so a rejected
/// name never hides an assignment inside its value.
static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)\b(?P<name>",
        candidate_name!(),
        r#")(?:\\?["'])?\s*[:=]\s*"#,
    ))
});

static VALUE: LazyLock<Regex> = LazyLock::new(|| re(concat!("^", value!())));

/// The short names `pass` and `pwd`. They need `=`, a quoted key or a key at
/// the start of a line, so `--- PASS: TestX` stays readable.
static SHORT_NAME: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r#"(?im)(?:\b(?:pass|pwd)\s*=|^[ \t]*(?:pass|pwd)[ \t]*:|["'](?:pass|pwd)\\?["']\s*:)\s*"#,
        value!(),
    ))
});

/// A YAML key whose value is a block scalar (`|` or `>`) on the lines below.
/// Group 1 is the key's indentation.
static YAML_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r#"(?im)^([ \t]*)(?:-[ \t]+)?["']?(?P<name>"#,
        candidate_name!(),
        r#")["']?[ \t]*:[ \t]*[|>][+\-0-9]*[ \t\r]*$"#,
    ))
});

/// fish `set -x NAME value`, Windows `setx NAME value`.
static SET: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r#"(?i)\b(?:set(?:[ \t]+-[a-z]+)*|setx)[ \t]+(?P<name>[A-Z0-9_\-]+)[ \t]+"#,
        r#"(?:"(?P<dq>[^"\n]+)|(?P<bare>[^\s"\-]\S*))"#,
    ))
});

/// `<password>value</password>`, with an optional namespace on the element.
static XML_ELEMENT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"<(?:[A-Za-z0-9_\-]+:)?(?P<name>[A-Za-z0-9_\-]+)(?:\s[^>]*)?>(?P<value>[^<\n]+)</")
});

/// Credentials in a header or a command-line flag: `Authorization: Bearer x`,
/// `--password x`. Group 1 is the value. Group 2 is a value after a bare
/// `Bearer`. Prose uses that word too, and the value must look like a token.
static HEADER_OR_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r#"(?i)(?:(?:\bauthorization\s*:\s*(?:bearer|basic|token)\s+|"#,
        r#"(?:^|\s)--?(?:password|passwd|pass|token|api-key|secret)\s+)"#,
        r#"([A-Za-z0-9._~+/\-]{6,}=*)|\bbearer\s+([A-Za-z0-9._~+/\-]{6,}=*))"#,
    ))
});

/// Other places a credential follows a known marker. The value is the first
/// group that matched.
static CONTEXT: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        // curl -u user:password, --user user:password
        r#"(?:^|\s)(?:-u|--user)(?:[ \t]+|=)['"]?[^\s:'"]+:([^\s'"]+)"#,
        // mysql -ppassword, mysql -p password
        r"\b(?:mysql|mysqldump|mysqladmin|mariadb|mariadb-dump)\b[^\n|;&]*?\s-p[ \t]*([^\s\-]\S*)",
        r"\bsshpass\b[^\n|;&]*?\s-p[ \t]*(\S+)",
        // gh secret set NAME --body value, -b value
        concat!(
            r"\bgh[ \t]+secret[ \t]+set\b[^\n|;&]*?[ \t](?:--body(?:[ \t]+|=)|-b[ \t]*)",
            r#"(?:"([^"\n]+)|'([^'\n]+)|([^\s"'\-]\S*))"#,
        ),
        // docker login -p, redis-cli -a, openssl -k and -passout pass:
        r"\b(?:docker|podman|nerdctl)[ \t]+login\b[^\n|;&]*?[ \t]-p[ \t]*([^\s\-]\S*)",
        r"\bredis-cli\b[^\n|;&]*?[ \t]-a[ \t]*([^\s\-]\S*)",
        r"\bopenssl\b[^\n|;&]*?[ \t]-k[ \t]+(\S+)",
        r"-pass(?:in|out)?[ \t]+pass:(\S+)",
        // ssh-keygen -N and -P, zip -P, 7z -p
        r#"\bssh-keygen\b[^\n|;&]*?[ \t]-[NP][ \t]*(?:"([^"\n]*)|'([^'\n]*)|([^\s"'\-]\S*))"#,
        r#"\b(?:un)?zip\b[^\n|;&]*?[ \t]-P[ \t]*(?:"([^"\n]+)|'([^'\n]+)|([^\s"'\-]\S*))"#,
        r#"\b7z[az]?\b[^\n|;&]*?[ \t]-p(?:"([^"\n]+)|'([^'\n]+)|([^\s"'\-]\S*))"#,
        // .netrc
        r"(?i)\bmachine\s+\S+(?:\s+login\s+\S+)?\s+password\s+(\S+)",
        r"(?im)^[ \t]*password[ \t]+(\S+)[ \t\r]*$",
        // <add key="DbPassword" value="..." />
        r#"(?i)<add\s+key\s*=\s*"[^"]*(?:secret|key|token|password|pwd|passphrase|credential)[^"]*"\s+value\s*=\s*"([^"\n]+)"#,
        // Hex in a key or signature parameter, a cookie or a signed URL.
        r#"(?i)\b(?:sig|signature|x-amz-signature|x-amz-credential|key|session|sessionid|session_id|sid|auth)\s*[=:]\s*["']?([0-9a-f]{32,})"#,
        r#"(?i)[?&](?:sig|signature)=([^&\s#"'<>]{16,})"#,
        r"(?i)[?&](?:api_?)?key=([A-Za-z0-9_\-]{16,})",
        // A token as the user of a URL, as in https://TOKEN@github.com.
        r"[a-zA-Z][a-zA-Z0-9+.\-]*://([A-Za-z0-9_\-]{32,})@",
        // A Twilio auth token next to its account SID.
        r"\bAC[0-9a-f]{32}\b[^\n]{0,80}?\b([0-9a-f]{32})\b",
    ]
    .into_iter()
    .map(re)
    .collect()
});

/// `htpasswd` and the rest of its command line.
static HTPASSWD: LazyLock<Regex> = LazyLock::new(|| re(r"\bhtpasswd\b([^\n|;&]*)"));

static WORD: LazyLock<Regex> = LazyLock::new(|| re(r"\S+"));

/// The password in `htpasswd -b [-c] file user password` or
/// `htpasswd -nb user password`, as a range of `text`.
fn htpasswd_password(c: &Captures) -> Option<Range<usize>> {
    let args = c.get(1)?;
    let mut flags = String::new();
    let mut positional = Vec::new();
    let mut takes_arg = false;
    for w in WORD.find_iter(args.as_str()) {
        if takes_arg {
            takes_arg = false;
        } else if positional.is_empty() && w.as_str().starts_with('-') {
            flags.push_str(w.as_str());
            // -C takes a cost and -r a round count.
            takes_arg = w.as_str().ends_with(['C', 'r']);
        } else {
            positional.push(w.range());
        }
    }
    if !flags.contains('b') {
        return None;
    }
    let r = positional.get(if flags.contains('n') { 1 } else { 2 })?;
    Some(args.start() + r.start..args.start() + r.end)
}

/// A value after a bare `Bearer` counts when it has a digit or is long.
fn looks_like_bearer_token(v: &str) -> bool {
    v.bytes().any(|b| b.is_ascii_digit()) || v.len() >= 20
}

/// The password in `scheme://user:password@host`. The user may be empty, as in
/// `redis://:password@host`. The password may hold `@`, running to the last
/// `@` before the host, or `/`, but not both. Group 1 is the password.
static CONNECTION: LazyLock<Regex> = LazyLock::new(|| {
    re(r"[a-zA-Z][a-zA-Z0-9+.\-]*://[^\s:/@]*:([^\s/?#]{3,}|[^\s?#@]{3,})@[^\s@/?#]")
});

// `=` only as base64 padding: `NAME=value` is never one token.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"[A-Za-z0-9+/_\-]{24,}={0,2}"));

/// Lowercase letters and digits only, as some services issue.
static LOWER_TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"\b[a-z0-9]{32,}\b"));

/// Values that look like secret assignments but aren't.
fn is_placeholder(v: &str) -> bool {
    let lower = v.to_ascii_lowercase();
    lower.starts_with("${")
        || lower.starts_with("process.env")
        || lower.starts_with("os.environ")
        || lower.starts_with("env(")
        || lower.starts_with("<")
        || lower.starts_with("your_")
        || lower.starts_with("your-")
        || matches!(
            lower.as_str(),
            "none"
                | "null"
                | "true"
                | "false"
                | "undefined"
                | "changeme"
                | "required"
                | "optional"
                | "value"
                // fetch() credentials modes
                | "same-origin"
                | "include"
                | "omit"
        )
        || lower.chars().all(|c| c == 'x' || c == '*' || c == '.')
        || lower.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// Whether `name` ends in a word that means a secret, so a short value counts.
fn clearly_secret(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "passphrase",
        "pass",
        "pwd",
        "secret",
        "token",
        "key",
        "credential",
        "credentials",
    ]
    .iter()
    .any(|w| lower.ends_with(w))
}

/// What a name says about the value assigned to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Name {
    /// A secret word such as `password`, `token` or `api_key`.
    Secret,
    /// Another name ending in `key`, such as `MASTER_KEY`. The value must look
    /// like a key.
    Key,
    /// `auth` or `_auth`, which hold base64 `user:password`.
    Auth,
}

/// Words that make a name secret when a word of the name ends in one, as in
/// `DB_PASSWORD`, `pgpassword` or `authToken`.
const SECRET_WORDS: [&str; 11] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "credential",
    "credentials",
    "apikey",
    "accesskey",
    "privatekey",
    "secretkey",
];

/// Last words that make a name describe a secret rather than hold one, as in
/// `token_type`, `secretName` or `token_uri`.
const QUALIFIERS: [&str; 34] = [
    "name",
    "names",
    "type",
    "kind",
    "uri",
    "url",
    "endpoint",
    "path",
    "file",
    "dir",
    "ttl",
    "expiry",
    "expires",
    "expiration",
    "length",
    "len",
    "count",
    "size",
    "field",
    "header",
    "prefix",
    "suffix",
    "label",
    "mode",
    "env",
    "var",
    "ref",
    "store",
    "manager",
    "provider",
    "version",
    "hint",
    "format",
    "limit",
];

/// Words before `key` that name a lookup or input key, not a secret one.
const PLAIN_KEYS: [&str; 51] = [
    "primary",
    "sort",
    "partition",
    "foreign",
    "hash",
    "range",
    "row",
    "cache",
    "unique",
    "index",
    "lookup",
    "map",
    "group",
    "dedup",
    "dedupe",
    "idempotency",
    "composite",
    "route",
    "storage",
    "query",
    "public",
    "pub",
    "data",
    "name",
    "value",
    "label",
    "id",
    "item",
    "i18n",
    "translation",
    "locale",
    "message",
    "event",
    "field",
    "column",
    "table",
    "object",
    "s3",
    "bucket",
    "alt",
    "ctrl",
    "shift",
    "meta",
    "cmd",
    "modifier",
    "hot",
    "short",
    "shortcut",
    "state",
    "cursor",
    "page",
];

/// The words of a name, lower case. Names split at `_`, `-`, `.` and at
/// camelCase humps, so `dbPass`, `db_pass` and `DB-PASS` read the same.
fn name_words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '_' | '-' | '.' | ':') {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            continue;
        }
        if c.is_ascii_uppercase() && !word.is_empty() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() || next_lower {
                words.push(std::mem::take(&mut word));
            }
        }
        word.push(c.to_ascii_lowercase());
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Whether a value assigned to `name` may be a secret, and of what kind.
/// Words are matched whole, so `tokenizer` and `passing` are not secret names.
fn name_kind(name: &str) -> Option<Name> {
    let words = name_words(name);
    let last = words.last()?.as_str();
    let secret_at = words.iter().enumerate().position(|(i, w)| {
        SECRET_WORDS.iter().any(|s| w.ends_with(s))
            || (i > 0 && matches!(w.as_str(), "pass" | "pwd"))
            || (i > 0
                && w == "key"
                && matches!(
                    words[i - 1].as_str(),
                    "api" | "access" | "private" | "secret"
                ))
    });
    if let Some(i) = secret_at {
        return (i + 1 == words.len() || !QUALIFIERS.contains(&last)).then_some(Name::Secret);
    }
    match words.as_slice() {
        [.., before, key] if key == "key" && !PLAIN_KEYS.contains(&before.as_str()) => {
            Some(Name::Key)
        }
        [auth] if auth == "auth" => Some(Name::Auth),
        _ => None,
    }
}

/// A URL with no user, password or query, as in `"token_uri": "https://..."`.
fn is_plain_url(v: &str) -> bool {
    v.split_once("://").is_some_and(|(scheme, rest)| {
        !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
            && !rest.contains(['@', '?'])
    })
}

/// A value for a [`Name::Key`]: eight or more characters with a digit or a
/// symbol, or sixteen or more of anything. `sortKey: createdAt` is not one.
fn looks_like_key(v: &str) -> bool {
    let n = v.chars().count();
    n >= 16
        || (n >= 8
            && v.chars()
                .any(|c| c.is_ascii_digit() || !(c.is_alphanumeric() || "_-.".contains(c))))
}

/// Standard or URL-safe base64, padding optional.
fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.trim_end_matches('=').bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Base64 of printable `user:password`, as Docker and npm store it. Text cut
/// short or run into other text may not decode, so a run of eight or more
/// base64 characters with mixed case and a digit counts too.
fn is_basic_auth(v: &str) -> bool {
    let decodes = base64_decode(v).is_some_and(|d| {
        d.len() >= 3
            && d[1..].contains(&b':')
            && d.iter().all(|b| b.is_ascii_graphic() || *b == b' ')
    });
    let run = v
        .split(|c: char| !(c.is_ascii_alphanumeric() || "+/=_-".contains(c)))
        .next()
        .unwrap_or_default();
    decodes || (run.len() >= 8 && mixed_case_and_digit(run))
}

fn mixed_case_and_digit(v: &str) -> bool {
    v.bytes().any(|b| b.is_ascii_uppercase())
        && v.bytes().any(|b| b.is_ascii_lowercase())
        && v.bytes().any(|b| b.is_ascii_digit())
}

/// Whether `v`, assigned to `name`, should be masked.
fn value_counts(kind: Name, name: &str, v: &str, quoted: bool) -> bool {
    if is_placeholder(v) || is_plain_url(v) {
        return false;
    }
    match kind {
        Name::Secret => v.chars().count() >= if quoted || clearly_secret(name) { 4 } else { 6 },
        Name::Key => looks_like_key(v),
        Name::Auth => is_basic_auth(v),
    }
}

/// A path or a variable reference, as in `PWD=/home/dev`.
fn path_like(v: &str) -> bool {
    let b = v.as_bytes();
    v.starts_with(['/', '~', '.', '$'])
        || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && b"\\/".contains(&b[2]))
}

/// The value of a [`VALUE`], [`SHORT_NAME`] or [`SET`] match, as a range of
/// the text the match began `offset` bytes into. A bare value drops trailing
/// punctuation, so `"max_tokens": 64000,` reads as a number.
fn assigned_value<'h>(c: &Captures<'h>, offset: usize) -> Option<(Range<usize>, &'h str, bool)> {
    let quoted = ["esc", "dq", "sq"].iter().find_map(|n| c.name(n));
    if let Some(v) = quoted {
        let s = v.as_str().trim();
        return Some((offset + v.start()..offset + v.end(), s, true));
    }
    let v = c.name("bare")?;
    let s = v.as_str().trim_end_matches([',', ';', '\'', ')', '}', ']']);
    let start = offset + v.start();
    Some((start..start + s.len(), s, false))
}

/// Shannon entropy in bits per character.
pub fn shannon_entropy(s: &str) -> f64 {
    let mut counts = [0u32; 256];
    let mut n = 0u32;
    for b in s.bytes() {
        counts[b as usize] += 1;
        n += 1;
    }
    if n == 0 {
        return 0.0;
    }
    let n = f64::from(n);
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = f64::from(c) / n;
            -p * p.log2()
        })
        .sum()
}

/// Upper and lower case letters and at least two digits.
fn mixed_classes(tok: &str) -> bool {
    tok.bytes().any(|b| b.is_ascii_uppercase())
        && tok.bytes().any(|b| b.is_ascii_lowercase())
        && tok.bytes().filter(u8::is_ascii_digit).count() >= 2
}

fn looks_random(tok: &str) -> bool {
    // Paths, identifiers and words have long letter runs and few digits.
    if !mixed_classes(tok) {
        return false;
    }
    // A path has word-like segments; a base64 key that holds `/` does not.
    let segments: Vec<&str> = tok.split('/').filter(|p| !p.is_empty()).collect();
    let wordy = |p: &str| {
        p.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
            || p.contains('.')
    };
    if segments.len() > 2 && segments.iter().filter(|p| wordy(p)).count() * 2 >= segments.len() {
        return false;
    }
    shannon_entropy(tok) >= 4.3
}

/// The share of `s` in word-like letter runs: four or more letters, all lower
/// case after an optional capital, as in `getUserProfile`.
fn word_share(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut in_words = 0;
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if b[i].is_ascii_uppercase() {
            i += 1;
        }
        while i < b.len() && b[i].is_ascii_lowercase() {
            i += 1;
        }
        if i == start {
            i += 1;
        } else if i - start >= 4 {
            in_words += i - start;
        }
    }
    in_words as f64 / b.len().max(1) as f64
}

/// A path segment that looks like a token rather than a name.
fn random_segment(seg: &str) -> bool {
    seg.len() >= 20
        && !seg.contains('.')
        && mixed_classes(seg)
        && word_share(seg) < 0.3
        && shannon_entropy(seg) >= ((seg.len() as f64).log2() - 0.7).min(4.3)
}

/// A lowercase token with enough digits and spread to be random. Hex is left
/// out: commit hashes and checksums are hex.
fn random_lowercase(tok: &str) -> bool {
    let digits = tok.bytes().filter(u8::is_ascii_digit).count();
    digits >= 4
        && tok.len() - digits >= 8
        && !tok.bytes().all(|b| b.is_ascii_hexdigit())
        && shannon_entropy(tok) >= 4.3
}

/// The indented lines under a YAML key that [`YAML_BLOCK`] matched, as one
/// range from the first content to the last, and where the scan stopped.
fn yaml_block(text: &str, key: &Captures) -> (Option<Range<usize>>, usize) {
    let indent = key.get(1).map_or(0, |m| m.len());
    let key_end = key.get(0).map_or(0, |m| m.end());
    let Some(nl) = text[key_end..].find('\n') else {
        return (None, text.len());
    };
    let mut at = key_end + nl + 1;
    let mut range: Option<Range<usize>> = None;
    while at < text.len() {
        let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        let line = &text[at..line_end];
        let content = line.trim_start_matches([' ', '\t']);
        let lead = line.len() - content.len();
        if !content.trim().is_empty() {
            if lead <= indent {
                return (range, at);
            }
            let end = at + line.trim_end().len();
            range = Some(range.map_or(at + lead..end, |r| r.start..end));
        }
        at = line_end + 1;
    }
    (range, text.len())
}

/// Whether a YAML block key names a secret. The short names count here too.
fn yaml_secret_key(name: &str) -> bool {
    name_kind(name).is_some()
        || name.eq_ignore_ascii_case("pass")
        || name.eq_ignore_ascii_case("pwd")
}

/// Image and document data in base64 starts with one of these.
const BASE64_MAGIC: [&str; 7] = [
    "iVBORw0KGgo",
    "/9j/",
    "R0lGOD",
    "UklGR",
    "JVBERi0",
    "PHN2Zy",
    "PD94bWw",
];

/// Prefixes of request, message and object ids that APIs print in logs.
const ID_PREFIXES: [&str; 12] = [
    "msg_",
    "req_",
    "toolu_",
    "srvtoolu_",
    "chatcmpl-",
    "call_",
    "resp_",
    "run_",
    "thread_",
    "asst_",
    "file_",
    "batch_",
];

/// A long token at `range` that is an id, a checksum, a public key or
/// encoded data rather than a secret.
fn known_non_secret(text: &str, range: &Range<usize>) -> bool {
    let tok = &text[range.clone()];
    let before = &text[..range.start];
    let key_type = before
        .strip_suffix(' ')
        .and_then(|b| b.split_whitespace().next_back())
        .unwrap_or_default();
    ID_PREFIXES.iter().any(|p| tok.starts_with(p))
        // Subresource integrity, as in npm lockfiles.
        || ["sha1-", "sha256-", "sha384-", "sha512-"].iter().any(|p| tok.starts_with(p))
        || BASE64_MAGIC.iter().any(|p| tok.starts_with(p))
        || before.ends_with("base64,")
        // go.sum
        || before.ends_with("h1:")
        // An SSH public key after its type, such as `ssh-ed25519`.
        || (tok.starts_with("AAAA")
            && ["ssh-", "ecdsa-", "sk-ssh-", "sk-ecdsa-"]
                .iter()
                .any(|p| key_type.starts_with(p)))
}

/// Finds likely secrets in `text` as written. Ranges are byte offsets.
fn detect(text: &str) -> Vec<Finding> {
    let mut found: Vec<Finding> = Vec::new();
    let mut push = |range: Range<usize>, kind: SecretKind| {
        if !range.is_empty() {
            found.push(Finding { range, kind });
        }
    };
    for p in KNOWN.iter() {
        for m in p.re.find_iter(text) {
            push(m.range(), SecretKind::KnownFormat(p.name));
        }
    }
    for c in ASSIGNMENT.captures_iter(text) {
        let (Some(all), Some(name)) = (c.get(0), c.name("name")) else {
            continue;
        };
        let Some(kind) = name_kind(name.as_str()) else {
            continue;
        };
        if let Some(vc) = VALUE.captures(&text[all.end()..])
            && let Some((range, v, quoted)) = assigned_value(&vc, all.end())
            && value_counts(kind, name.as_str(), v, quoted)
        {
            push(range, SecretKind::Assignment);
        }
    }
    for c in SHORT_NAME.captures_iter(text) {
        let Some((range, v, quoted)) = assigned_value(&c, 0) else {
            continue;
        };
        // `pass = good` is code comparing or assigning words, not a password.
        let head = c.get(0).map_or("", |m| &text[m.start()..range.start]);
        let code = !quoted
            && head.contains('=')
            && head.trim().contains(char::is_whitespace)
            && v.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_');
        if v.chars().count() >= 4 && !code && !is_placeholder(v) && !path_like(v) {
            push(range, SecretKind::Assignment);
        }
    }
    // A key inside an earlier block lies within that block's range, so the
    // scan resumes after it and runs once over the text.
    let mut scanned_to = 0;
    for c in YAML_BLOCK.captures_iter(text) {
        let starts_at = c.get(0).map_or(0, |m| m.start());
        if starts_at < scanned_to || !c.name("name").is_some_and(|n| yaml_secret_key(n.as_str())) {
            continue;
        }
        let (range, stopped) = yaml_block(text, &c);
        scanned_to = stopped;
        if let Some(range) = range {
            push(range, SecretKind::Assignment);
        }
    }
    for c in SET.captures_iter(text) {
        if let Some(name) = c.name("name")
            && let Some(kind) = name_kind(name.as_str())
            && let Some((range, v, _)) = assigned_value(&c, 0)
            && v.chars().count() >= 3
            && value_counts(kind, name.as_str(), v, true)
        {
            push(range, SecretKind::Assignment);
        }
    }
    for c in XML_ELEMENT.captures_iter(text) {
        let (Some(name), Some(v)) = (c.name("name"), c.name("value")) else {
            continue;
        };
        let value = v.as_str().trim();
        let counts = match name_kind(name.as_str()) {
            Some(kind) => value_counts(kind, name.as_str(), value, true),
            None => name.as_str().eq_ignore_ascii_case("pwd") && !is_placeholder(value),
        };
        if counts && value.chars().count() >= 3 {
            push(v.range(), SecretKind::Assignment);
        }
    }
    for c in HEADER_OR_FLAG.captures_iter(text) {
        let value = c
            .get(1)
            .or_else(|| c.get(2).filter(|v| looks_like_bearer_token(v.as_str())));
        if let Some(v) = value
            && !is_placeholder(v.as_str())
        {
            push(v.range(), SecretKind::Assignment);
        }
    }
    for r in CONTEXT.iter() {
        for c in r.captures_iter(text) {
            let value: Option<Match> = c.iter().skip(1).flatten().next();
            if let Some(v) = value
                && v.as_str().trim().chars().count() >= 3
                && !is_placeholder(v.as_str().trim())
            {
                push(v.range(), SecretKind::Assignment);
            }
        }
    }
    for c in HTPASSWD.captures_iter(text) {
        if let Some(range) = htpasswd_password(&c) {
            push(range, SecretKind::Assignment);
        }
    }
    for c in CONNECTION.captures_iter(text) {
        // A slash after only digits is a port and a path, as in
        // `http://host:8080/users/@me`.
        if let Some(v) = c.get(1)
            && v.as_str()
                .split_once('/')
                .is_none_or(|(head, _)| !head.bytes().all(|b| b.is_ascii_digit()))
        {
            push(v.range(), SecretKind::ConnectionString);
        }
    }
    for m in TOKEN.find_iter(text) {
        let tok = m.as_str();
        if known_non_secret(text, &m.range()) {
            continue;
        }
        if looks_random(tok) {
            push(m.range(), SecretKind::HighEntropy);
        } else if tok.contains('/') {
            let mut at = m.start();
            for seg in tok.split('/') {
                if random_segment(seg) {
                    push(at..at + seg.len(), SecretKind::HighEntropy);
                }
                at += seg.len() + 1;
            }
        }
    }
    for m in LOWER_TOKEN.find_iter(text) {
        if random_lowercase(m.as_str()) {
            push(m.range(), SecretKind::HighEntropy);
        }
    }
    found
}

/// Text derived from an original, with the original byte range each of its
/// bytes came from.
struct View {
    text: String,
    src: Vec<(usize, usize)>,
}

impl View {
    fn of(text: &str) -> View {
        let mut src = Vec::with_capacity(text.len());
        for (i, c) in text.char_indices() {
            src.extend(std::iter::repeat_n((i, i + c.len_utf8()), c.len_utf8()));
        }
        View {
            text: text.to_string(),
            src,
        }
    }

    /// The original range behind `r`, a range of this view on char boundaries.
    fn original(&self, r: &Range<usize>) -> Range<usize> {
        self.src[r.start].0..self.src[r.end - 1].1
    }

    /// A new view. `decode` looks at the rest of the text and returns how many
    /// bytes it consumes and the char they become, if any. Where it returns
    /// `None`, one char is copied.
    fn derive(&self, decode: Decode) -> View {
        let t = &self.text;
        let mut out = View {
            text: String::with_capacity(t.len()),
            src: Vec::with_capacity(t.len()),
        };
        let mut i = 0;
        while let Some(c) = t[i..].chars().next() {
            let (n, ch) = decode(&t[i..]).unwrap_or((c.len_utf8(), Some(c)));
            if let Some(ch) = ch {
                let from = (self.src[i].0, self.src[i + n - 1].1);
                out.src.extend(std::iter::repeat_n(from, ch.len_utf8()));
                out.text.push(ch);
            }
            i += n;
        }
        out
    }
}

/// A CSI or OSC terminal escape sequence at the start of `s`, dropped.
fn decode_ansi(s: &str) -> Option<(usize, Option<char>)> {
    let b = s.as_bytes();
    let (osc, body) = match b {
        [0x1b, b'[', ..] => (false, 2),
        [0x1b, b']', ..] => (true, 2),
        [0xc2, 0x9b, ..] => (false, 2),
        [0xc2, 0x9d, ..] => (true, 2),
        _ => return None,
    };
    let mut i = body;
    if osc {
        while i < b.len() {
            match b[i] {
                0x07 => return Some((i + 1, None)),
                0x1b if b.get(i + 1) == Some(&b'\\') => return Some((i + 2, None)),
                0x1b => return Some((i, None)),
                0xc2 if b.get(i + 1) == Some(&0x9c) => return Some((i + 2, None)),
                _ => i += 1,
            }
        }
        return Some((i, None));
    }
    while i < b.len() && (0x30..=0x3f).contains(&b[i]) {
        i += 1;
    }
    while i < b.len() && (0x20..=0x2f).contains(&b[i]) {
        i += 1;
    }
    if i < b.len() && (0x40..=0x7e).contains(&b[i]) {
        i += 1;
    }
    Some((i, None))
}

fn hex4(s: &str) -> Option<u32> {
    let h = s.get(..4)?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

/// A JSON string escape at the start of `s`, decoded.
fn decode_json(s: &str) -> Option<(usize, Option<char>)> {
    let rest = s.strip_prefix('\\')?;
    let c = match rest.as_bytes().first()? {
        b'"' => '"',
        b'\\' => '\\',
        b'/' => '/',
        b'n' => '\n',
        b't' => '\t',
        b'r' => '\r',
        b'b' => '\u{8}',
        b'f' => '\u{c}',
        b'u' => {
            let hi = hex4(&rest[1..])?;
            if (0xd800..0xdc00).contains(&hi)
                && let Some(lo) = rest[5..].strip_prefix("\\u").and_then(hex4)
                && (0xdc00..0xe000).contains(&lo)
            {
                let c = char::from_u32(0x10000 + ((hi - 0xd800) << 10) + (lo - 0xdc00))?;
                return Some((12, Some(c)));
            }
            return Some((6, Some(char::from_u32(hi).unwrap_or('\u{fffd}'))));
        }
        _ => return None,
    };
    Some((2, Some(c)))
}

/// A percent-encoded printable ASCII character at the start of `s`, decoded.
fn decode_percent(s: &str) -> Option<(usize, Option<char>)> {
    let h = s.strip_prefix('%')?.get(..2)?;
    let v = u8::from_str_radix(h, 16).ok()?;
    (0x21..0x7f)
        .contains(&v)
        .then_some((3, Some(char::from(v))))
}

/// An HTML character reference at the start of `s`, such as `&quot;` or
/// `&#x3d;`, decoded.
fn decode_html(s: &str) -> Option<(usize, Option<char>)> {
    let rest = s.strip_prefix('&')?;
    let end = rest.bytes().take(10).position(|b| b == b';')?;
    let c = match &rest[..end] {
        "quot" => '"',
        "apos" => '\'',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        r => {
            let num = r.strip_prefix('#')?;
            let (digits, radix) = match num.strip_prefix(['x', 'X']) {
                Some(h) => (h, 16),
                None => (num, 10),
            };
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return None;
            }
            char::from_u32(u32::from_str_radix(digits, radix).ok()?)?
        }
    };
    Some((end + 2, Some(c)))
}

/// A `\xHH` escape of a printable ASCII character at the start of `s`, decoded.
fn decode_hex_escape(s: &str) -> Option<(usize, Option<char>)> {
    let h = s.strip_prefix("\\x")?.get(..2)?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u8::from_str_radix(h, 16).ok()?;
    (0x20..0x7f)
        .contains(&v)
        .then_some((4, Some(char::from(v))))
}

/// A terminal escape sequence at the start of `s`, read as a space. Where an
/// escape sits between two words, dropping it would join them.
fn decode_ansi_gap(s: &str) -> Option<(usize, Option<char>)> {
    decode_ansi(s).map(|(n, _)| (n, Some(' ')))
}

type Decode = fn(&str) -> Option<(usize, Option<char>)>;

/// Whether a decoding step can change a text.
type Wanted = fn(&str) -> bool;

fn has_ansi(t: &str) -> bool {
    t.contains(['\u{1b}', '\u{9b}', '\u{9d}'])
}

/// Passes over the decoding steps. Each pass undoes one layer of each
/// encoding, and logs nest JSON in JSON in shell strings several layers deep.
const MAX_PASSES: usize = 8;

/// Decoded views of `text`, each built on the one before, until decoding
/// changes nothing more. Terminal escapes are both dropped and read as
/// spaces, in two chains of views.
fn views(text: &str) -> Vec<View> {
    let mut out = chain(text, decode_ansi);
    if has_ansi(text) {
        out.extend(chain(text, decode_ansi_gap));
    }
    out
}

fn chain(text: &str, ansi: Decode) -> Vec<View> {
    let steps: [(Wanted, Decode); 5] = [
        (has_ansi, ansi),
        (|t| t.contains('\\'), decode_json),
        (|t| t.contains('%'), decode_percent),
        (|t| t.contains('&') && t.contains(';'), decode_html),
        (|t| t.contains("\\x"), decode_hex_escape),
    ];
    let mut identity: Option<View> = None;
    let mut out: Vec<View> = Vec::new();
    for _ in 0..MAX_PASSES {
        let mut changed = false;
        for (wanted, decode) in steps {
            let cur = out.last().map_or(text, |v| v.text.as_str());
            if !wanted(cur) {
                continue;
            }
            let base = match out.last() {
                Some(v) => v,
                None => identity.get_or_insert_with(|| View::of(text)),
            };
            let next = base.derive(decode);
            if next.text != cur {
                out.push(next);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    out
}

/// Finds likely secrets in `text`. Ranges are byte offsets and never overlap.
pub fn find_secrets(text: &str) -> Vec<Finding> {
    let mut found = detect(text);
    for view in views(text) {
        found.extend(detect(&view.text).into_iter().map(|f| Finding {
            range: view.original(&f.range),
            kind: f.kind,
        }));
    }
    merge(found)
}

/// Sorts findings and merges overlapping ones, keeping the first kind.
fn merge(mut found: Vec<Finding>) -> Vec<Finding> {
    found.sort_by_key(|f| (f.range.start, std::cmp::Reverse(f.range.end)));
    let mut merged: Vec<Finding> = Vec::with_capacity(found.len());
    for f in found {
        match merged.last_mut() {
            Some(last) if f.range.start < last.range.end => {
                last.range.end = last.range.end.max(f.range.end);
            }
            _ => merged.push(f),
        }
    }
    merged
}

/// The text shown in place of a secret.
pub const MASK: &str = "••••••••";

/// How far either side of a cut [`truncate_clear_of_secrets`] looks for a
/// secret that crosses it, in bytes.
const CUT_WINDOW: usize = 8 * 1024;

/// The mask for one line of a secret. A known key format keeps its first four
/// characters, such as `sk-a`, to tell two keys apart. Passwords and
/// other values keep nothing.
pub fn mask(secret: &str, kind: SecretKind) -> String {
    let keeps_prefix = matches!(kind, SecretKind::KnownFormat(name) if !NO_PREFIX.contains(&name))
        && secret.len() >= 16;
    if keeps_prefix {
        secret.chars().take(4).chain(MASK.chars()).collect()
    } else {
        MASK.to_string()
    }
}

/// Replaces likely secrets with [`MASK`]. A secret over several lines becomes
/// one mask per line, keeping the line count.
pub fn redact(text: &str) -> String {
    let findings = find_secrets(text);
    if findings.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for f in findings {
        out.push_str(&text[last..f.range.start]);
        let secret = &text[f.range.clone()];
        for (i, part) in secret.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            if i == 0 {
                out.push_str(&mask(secret, f.kind));
            } else if !part.is_empty() {
                out.push_str(MASK);
            }
        }
        last = f.range.end;
    }
    out.push_str(&text[last..]);
    out
}

/// Cuts `text` to at most `max` characters. When the cut would leave part of
/// a secret that masking no longer recognizes, such as a value without its
/// closing quote or a token too short to look random, the cut moves back to
/// the start of that secret.
pub fn truncate_clear_of_secrets(text: &str, max: usize) -> &str {
    let cut = truncate_chars(text, max);
    if cut.len() == text.len() {
        return text;
    }
    let lo = text.floor_char_boundary(cut.len().saturating_sub(CUT_WINDOW));
    let hi = text.ceil_char_boundary(cut.len().saturating_add(CUT_WINDOW).min(text.len()));
    let whole = find_secrets(&text[lo..hi]);
    let mut end = cut.len() - lo;
    loop {
        let kept = find_secrets(&text[lo..lo + end]);
        let exposed = whole
            .iter()
            .map(|f| f.range.start..f.range.end.min(end))
            .find(|r| !r.is_empty() && !covered(&kept, r));
        match exposed {
            Some(r) => end = r.start,
            None => return &text[..lo + end],
        }
    }
}

/// Whether `findings`, sorted and merged, cover every byte of `range`.
fn covered(findings: &[Finding], range: &Range<usize>) -> bool {
    let mut at = range.start;
    for f in findings {
        if f.range.start > at {
            break;
        }
        at = at.max(f.range.end);
        if at >= range.end {
            return true;
        }
    }
    at >= range.end
}

/// Applies [`redact`] unless `reveal` is set.
pub fn maybe_redact(text: &str, reveal: bool) -> String {
    if reveal {
        text.to_string()
    } else {
        redact(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<SecretKind> {
        find_secrets(text).into_iter().map(|f| f.kind).collect()
    }

    // Test keys are assembled at runtime so this file never holds a literal
    // that a secret scanner would flag.
    fn fake(prefix: &str, body: &str, n: usize) -> String {
        format!("{prefix}{}", body.repeat(n))
    }

    #[test]
    fn detects_known_formats() {
        let aws = fake("AKIA", "Q7ZT", 4);
        assert_eq!(
            kinds(&format!("key {aws} end")),
            vec![SecretKind::KnownFormat("aws_access_key")]
        );
        let gh = fake("ghp_", "a1B2c3D4e5F6", 3);
        assert_eq!(kinds(&gh), vec![SecretKind::KnownFormat("github_token")]);
        let ant = fake("sk-ant-api03-", "Zx9Qw8Er7Ty6", 3);
        assert_eq!(kinds(&ant), vec![SecretKind::KnownFormat("anthropic_key")]);
        let stripe = fake("sk_live_", "4eC39HqLyjWDarjt", 2);
        assert_eq!(kinds(&stripe), vec![SecretKind::KnownFormat("stripe_key")]);
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert_eq!(kinds(jwt)[0], SecretKind::KnownFormat("jwt"));
    }

    #[test]
    fn detects_private_key_blocks() {
        let text = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----\nafter";
        let r = redact(text);
        assert!(r.starts_with(MASK));
        assert!(r.ends_with("\nafter"));
    }

    #[test]
    fn env_assignment_keeps_the_name_visible() {
        let key = fake(&["sk", "_test_"].concat(), "Zq3Lx9Vb2Nw7", 2);
        let r = redact(&format!("STRIPE_SECRET_KEY={key}"));
        assert!(r.starts_with("STRIPE_SECRET_KEY="), "{r}");
        assert!(!r.contains(&key));
    }

    #[test]
    fn detects_env_assignments() {
        let text =
            "PORT=3000\nDATABASE_PASSWORD=hunter2hunter2\nexport STRIPE_SECRET=abcdef123456\n";
        let r = redact(text);
        assert!(r.contains("PORT=3000"));
        assert!(!r.contains("hunter2hunter2"));
        assert!(!r.contains("abcdef123456"));
    }

    #[test]
    fn detects_json_style_assignments() {
        let r = redact(r#"{"api_key": "q8Wm2LkPz0", "name": "demo"}"#);
        assert!(!r.contains("q8Wm2LkPz0"));
        assert!(r.contains(r#""name": "demo""#));
    }

    #[test]
    fn ignores_placeholders() {
        assert!(find_secrets("API_KEY=${API_KEY}").is_empty());
        assert!(find_secrets("token = process.env.TOKEN").is_empty());
        assert!(find_secrets("PASSWORD=changeme").is_empty());
    }

    #[test]
    fn masks_connection_string_passwords() {
        let r = redact("postgres://app:s3cretpw@db.internal:5432/app");
        assert_eq!(r, format!("postgres://app:{MASK}@db.internal:5432/app"));
    }

    #[test]
    fn detects_high_entropy_tokens() {
        let tok = "Zq3Lx9Vb2Nw7Kd5Rt8Hy1Mf4Pg6Cj0Ae";
        assert_eq!(kinds(&format!("token: {tok}")).len(), 1);
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        let samples = [
            "The quick brown fox jumps over the lazy dog.",
            "src/components/SessionTimeline/VirtualList.svelte",
            "commit 3f9a1c2b7e4d5f6a8b9c0d1e2f3a4b5c6d7e8f90",
            "550e8400-e29b-41d4-a716-446655440000",
            "cargo test --workspace --all-features -- --nocapture",
            "fn parse_incremental_chunks_equals_whole_file()",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "\"input_tokens\": 182345, \"max_tokens\": 64000",
        ];
        for s in samples {
            assert!(find_secrets(s).is_empty(), "false positive: {s}");
        }
    }

    #[test]
    fn redact_keeps_a_short_prefix_and_surrounding_text() {
        let aws = fake("AKIA", "Q7ZT", 4);
        let r = redact(&format!("a {aws} b"));
        assert_eq!(r, format!("a AKIA{MASK} b"));
    }

    #[test]
    fn overlapping_findings_merge() {
        let gh = fake("ghp_", "a1B2c3D4e5F6", 3);
        let text = format!("GITHUB_TOKEN={gh}");
        assert_eq!(find_secrets(&text).len(), 1);
    }

    #[test]
    fn findings_in_decoded_views_map_back_to_the_original_bytes() {
        let json = r#"{\\\"password\\\":\\\"Nb4kWq7Rz2Lm\\\"}"#;
        assert_eq!(
            redact(json),
            format!(r#"{{\\\"password\\\":\\\"{MASK}\\\"}}"#)
        );
        let ansi = "\x1b[32mDB_PASSWORD\x1b[0m=\x1b[1mFa9Wp3Ys6Nk\x1b[0m";
        assert_eq!(
            redact(ansi),
            format!("\x1b[32mDB_PASSWORD\x1b[0m=\x1b[1m{MASK}\x1b[0m")
        );
        let encoded = "the value is Wv6Tn3Hb8Kq1Ld%2B4Xs7Pf9Mc2Gy%2FJr5Ze0Ao end";
        assert_eq!(redact(encoded), format!("the value is {MASK} end"));
    }

    #[test]
    fn a_token_segment_in_a_path_is_masked_alone() {
        let r = redact("/srv/vault/keys/Tq8Wd3Xk6Pz1Rn5Mb9Vc2Hy4/cert.pem");
        assert_eq!(r, format!("/srv/vault/keys/{MASK}/cert.pem"));
    }

    #[test]
    fn entropy_matches_known_values() {
        assert!((shannon_entropy("aaaa") - 0.0).abs() < 1e-9);
        assert!((shannon_entropy("abcd") - 2.0).abs() < 1e-9);
    }
}
