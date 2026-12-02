//! Strings that must never reach the screen unmasked, in the redaction
//! functions and in every index query that shows log text.

#![allow(clippy::unwrap_used)] // clippy.toml covers #[test] functions, not helpers.

use flightlog_core::discover::{Roots, discover};
use flightlog_core::export::export_markdown;
use flightlog_core::index::Index;
use flightlog_core::redact::{MASK, redact, truncate_clear_of_secrets};
use proptest::prelude::*;
use serde_json::json;

/// A secret built at runtime. No literal in this file trips a secret scanner.
fn s(parts: &[&str]) -> String {
    parts.concat()
}

fn anthropic_key() -> String {
    s(&["sk-ant-", "api03-", "Zx9Qw8Er7Ty6Ui5Op4As3Df2Gh1"])
}

/// Base64 lines of a key body. Lines without digits don't look random on
/// their own. Only whole-block detection masks them.
fn pem_body() -> Vec<String> {
    (0..26)
        .map(|i| {
            if i % 2 == 0 {
                format!("Mx{i:02}Q7ZtLp9Wz3Vb1Nc5Rt8Hy2Mf4Pg6Cj0AeZq3Lx9Vb2Nw7Kd5Rt8Hy1Mf4Pg6C")
            } else {
                let c = char::from(b'A' + i as u8);
                format!("MIIE{c}owIBAAKCAQEAuZxvQwertyLkjhgfdsaPoiuytrewqMnbvcxzAsdfghjklQw")
            }
        })
        .collect()
}

/// (what the case covers, input, the secret part that must not survive)
fn corpus() -> Vec<(&'static str, String, String)> {
    let hex = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".to_string();
    let lower = "vk3hq8wmz2lpo9xr4tn6yb".to_string();
    let pw_spaces = "correct horse battery staple".to_string();
    let aws_secret = s(&["wJalrXUtnFEMI/K7MDENG/", "bPxRfiCYzQ3k9mLw2Hj"]);
    let slack = s(&[
        "https://hooks.slack.com/services/",
        "T024BE7LD/B0Q3K2Z8P/",
        "x9Ld2kQ8vHm4Tz7Wp1Rn5Yc3",
    ]);
    let pgp_body =
        "lQOYBGXk3ZsBCADJ8m2kQx7Lp9Wz3Vb1Nc5Rt8Hy2Mf4\nPg6Cj0AeZq3Lx9Vb2Nw7Kd5Rt8Hy1Mf4Pg6Cj0AeQw";
    let rsa = format!(
        "-----BEGIN RSA {}-----\n{}\n-----END RSA {}-----",
        "PRIVATE KEY",
        pem_body().join("\n"),
        "PRIVATE KEY"
    );
    vec![
        (
            "A4 bearer hex",
            format!("Authorization: Bearer {hex}"),
            hex.clone(),
        ),
        (
            "A4 bearer lowercase",
            format!("curl -H 'Authorization: Bearer {lower}' https://api"),
            lower.clone(),
        ),
        (
            "A4 bare bearer",
            format!("use Bearer {lower} for the call"),
            lower.clone(),
        ),
        (
            "A4 x-api-key header",
            format!("X-Api-Key: {lower}"),
            lower.clone(),
        ),
        (
            "A4 x-auth-token header",
            format!("x-auth-token: \"{lower}\""),
            lower.clone(),
        ),
        (
            "A4 redis empty user",
            "redis://:hunter2hunter2@cache:6379/0".into(),
            "hunter2hunter2".into(),
        ),
        (
            "A4 pgp private key",
            format!(
                "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\n{pgp_body}\n-----END PGP PRIVATE KEY BLOCK-----"
            ),
            "Pg6Cj0AeZq3Lx9Vb2Nw7".into(),
        ),
        ("A3 rsa private key", rsa, pem_body()[13].clone()),
        (
            "A4 DB_PASS",
            "DB_PASS=tr0ub4dor&3x".into(),
            "tr0ub4dor&3x".into(),
        ),
        (
            "A4 MYSQL_PWD",
            "MYSQL_PWD=tr0ub4dor&3x".into(),
            "tr0ub4dor&3x".into(),
        ),
        (
            "A4 --password flag",
            "mysql --password tr0ub4dor3x -u root".into(),
            "tr0ub4dor3x".into(),
        ),
        (
            "A4 slack webhook",
            format!("post to {slack}"),
            "x9Ld2kQ8vHm4Tz7Wp1Rn5Yc3".into(),
        ),
        (
            "A4 aws secret key alone",
            format!("the key is {aws_secret}"),
            aws_secret.clone(),
        ),
        (
            "A5 double-quoted value with spaces",
            format!("PASSWORD=\"{pw_spaces}\""),
            "horse battery staple".into(),
        ),
        (
            "A5 single-quoted value with spaces",
            format!("password: '{pw_spaces}'"),
            "battery staple".into(),
        ),
        (
            "A2 json-escaped",
            format!(r#"{{\"api_key\": \"{lower}\"}}"#),
            lower.clone(),
        ),
        (
            "A2 json-escaped in a command",
            format!(r#"run --env {{\"db_password\":\"{lower}\"}}"#),
            lower.clone(),
        ),
        (
            "A6 no prefix on a password",
            "DATABASE_PASSWORD=hunter2hunter2".into(),
            "hunt".into(),
        ),
        (
            "A6 no prefix on a connection password",
            "postgres://app:s3cretpw4x@db:5432/app".into(),
            "s3cr".into(),
        ),
        (
            "known format",
            format!("deploy with {}", anthropic_key()),
            anthropic_key(),
        ),
        (
            "json escaped twice",
            r#"{\\\"password\\\":\\\"Nb4kWq7Rz2Lm\\\"}"#.into(),
            "Nb4kWq7Rz2Lm".into(),
        ),
        (
            "json escaped quote inside a value",
            r#"{"password":"Jh\"5Tg8Rf3Ed6"}"#.into(),
            "5Tg8Rf3Ed6".into(),
        ),
        (
            "json value that starts with an escaped quote",
            r#"{"password":"\"Pk2Vn9Bx4Lq7\""}"#.into(),
            "Pk2Vn9Bx4Lq7".into(),
        ),
        (
            "token segment inside a path",
            "GET https://vault.internal/v1/vault/keys/Tq8Wd3Xk6Pz1Rn5Mb9Vc2Hy4/cert.pem".into(),
            "Tq8Wd3Xk6Pz1Rn5Mb9Vc2Hy4".into(),
        ),
        (
            "discord webhook",
            s(&[
                "https://discord.com/api/webhooks/",
                "1234567890123456789/",
                "Zq3Lx9Vb2Nw7Kd5Rt8Hy1Mf4Pg6Cj0AeQw-Er7Ty_6Ui5Op4As3Df2Gh1Jk8Lz0Xc9Vb",
            ]),
            "Er7Ty_6Ui5Op4As3Df2Gh1Jk8Lz0Xc9Vb".into(),
        ),
        (
            "teams webhook",
            s(&[
                "https://contoso.webhook.office.com/webhookb2/",
                "3f2b1c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d@9a8b7c6d-5e4f-4a3b-2c1d-0e9f8a7b6c5d/",
                "IncomingWebhook/",
                "4e7f1a9c2b6d8e3f5a0c7b1d9e2f4a6c/",
                "1d2c3b4a-5f6e-4d7c-8b9a-0f1e2d3c4b5a",
            ]),
            "4e7f1a9c2b6d8e3f5a0c7b1d9e2f4a6c".into(),
        ),
        (
            "curl -u",
            "curl -u admin:Wm5Ty8Qa2Zs https://api.internal/v1".into(),
            "Wm5Ty8Qa2Zs".into(),
        ),
        (
            "curl --user",
            "curl --user admin:Rb7Ux3Ne9Hc https://api.internal/v1".into(),
            "Rb7Ux3Ne9Hc".into(),
        ),
        (
            "mysql attached -p",
            "mysql -uroot -pGv4Jm8Lc2Xq app < dump.sql".into(),
            "Gv4Jm8Lc2Xq".into(),
        ),
        (
            "mysql separate -p",
            "mysql -u root -p Kc9Fz3Wd6Ys app".into(),
            "Kc9Fz3Wd6Ys".into(),
        ),
        (
            "sshpass",
            "sshpass -p Hq2Bn7Tm4Vx ssh deploy@host".into(),
            "Hq2Bn7Tm4Vx".into(),
        ),
        (
            "netrc",
            "machine api.internal login deploy password Lx6Pd1Rw8Gk".into(),
            "Lx6Pd1Rw8Gk".into(),
        ),
        (
            "odbc Pwd",
            "Driver={ODBC Driver 18};Server=db;Uid=sa;Pwd=Ue3Kv9Sb5Ja;".into(),
            "Ue3Kv9Sb5Ja".into(),
        ),
        (
            "xml password element",
            "<password>Ow2Nf6Ic8Mr</password>".into(),
            "Ow2Nf6Ic8Mr".into(),
        ),
        (
            "config add key",
            r#"<add key="DbPassword" value="Ap5Ej9Qh3Wt" />"#.into(),
            "Ap5Ej9Qh3Wt".into(),
        ),
        (
            "fish set -x",
            "set -x GITHUB_TOKEN Yd8Rs2Kn6Bv".into(),
            "Yd8Rs2Kn6Bv".into(),
        ),
        (
            "windows setx",
            "setx API_KEY Ik4Wg7Zc1Ht".into(),
            "Ik4Wg7Zc1Ht".into(),
        ),
        (
            "pass name",
            "pass=Sn6Cu2Fy8Do".into(),
            "Sn6Cu2Fy8Do".into(),
        ),
        (
            "passphrase name",
            "passphrase: Bt3Hw9Vk4Zr".into(),
            "Bt3Hw9Vk4Zr".into(),
        ),
        (
            "pwd name",
            "pwd=Xe7Mq1Gj5Na".into(),
            "Xe7Mq1Gj5Na".into(),
        ),
        (
            "unquoted value with a comma",
            "PASSWORD=Qj4v,Lw2pTz9wKe".into(),
            "Lw2pTz9wKe".into(),
        ),
        (
            "unquoted value with a semicolon",
            "API_KEY=Dh5r;Mx8kPn3sWa".into(),
            "Mx8kPn3sWa".into(),
        ),
        (
            "short value for a clear secret name",
            "DB_PASSWORD=Vq7z".into(),
            "Vq7z".into(),
        ),
        (
            "yaml block scalar",
            "db:\n  secret: |\n    Cm4Xt8Lw2Qp6Rz\n    Hy1Mf4Pg6Cj0\nnext: 1".into(),
            "Cm4Xt8Lw2Qp6Rz".into(),
        ),
        (
            "connection password with an at sign",
            "postgres://app:Kw2r@Lx7pTz9wYm@db:5432/app".into(),
            "Lx7pTz9wYm".into(),
        ),
        (
            "ansi colors around a known key",
            format!("\x1b[33m{}\x1b[0m", s(&["AKIA", "R7ZTQ7ZTQ7ZTQ7ZT"])),
            s(&["AKIA", "R7ZTQ7ZTQ7ZTQ7ZT"]),
        ),
        (
            "ansi colors around an assignment",
            "\x1b[32mDB_PASSWORD\x1b[0m=\x1b[1mFa9Wp3Ys6Nk\x1b[0m".into(),
            "Fa9Wp3Ys6Nk".into(),
        ),
        (
            "ansi code inside a key",
            s(&["sk-ant-api03-Zx9Qw8", "\x1b[1m", "Er7Ty6Ui5Op4As3Df2Gh1"]),
            "Er7Ty6Ui5Op4As3Df2Gh1".into(),
        ),
        (
            "osc sequence before a value",
            "DB_PASSWORD=\x1b]8;;\x07Gm3Ka8Vr5Tz".into(),
            "Gm3Ka8Vr5Tz".into(),
        ),
        (
            "hex signature parameter",
            "https://cdn.example.com/a.png?exp=1700000000&sig=7c4a8d09ca3762af61e59520943dc264".into(),
            "7c4a8d09ca3762af61e59520943dc264".into(),
        ),
        (
            "amz signature",
            "X-Amz-Signature=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into(),
        ),
        (
            "session cookie",
            "Cookie: session=5d41402abc4b2a76b9719d911017c592ab".into(),
            "5d41402abc4b2a76b9719d911017c592ab".into(),
        ),
        (
            "hex key parameter",
            "key=a3f1c9e7b5d2048f6e1a9c3b7d5f2e8a".into(),
            "a3f1c9e7b5d2048f6e1a9c3b7d5f2e8a".into(),
        ),
        (
            "twilio account sid",
            s(&[
                "client = Client(\"AC",
                "b1e3d5f7a9c2e4f6b8d0a1c3e5f7b9d2",
                "\", \"8f2e4d6c1b3a5e7d9c0b2a4f6e8d1c3b\")",
            ]),
            "b1e3d5f7a9c2e4f6b8d0a1c3e5f7b9d2".into(),
        ),
        (
            "twilio auth token",
            s(&[
                "client = Client(\"AC",
                "c2f4e6a8b0d1f3a5c7e9b1d3f5a7c9e1",
                "\", \"9a1b3c5d7e9f2a4b6c8d0e1f3a5b7c9d\")",
            ]),
            "9a1b3c5d7e9f2a4b6c8d0e1f3a5b7c9d".into(),
        ),
        (
            "percent-encoded signature",
            "https://acct.blob.core.windows.net/c/f?sv=2021&sp=r&sig=Zq3Lx9Vb2Nw7Kd%2B5Rt8Hy1Mf4Pg6%2FCj0AeQw%3D"
                .into(),
            "%2FCj0AeQw%3D".into(),
        ),
        (
            "percent-encoded token without a name",
            "the value is Wv6Tn3Hb8Kq1Ld%2B4Xs7Pf9Mc2Gy%2FJr5Ze0Ao".into(),
            "%2FJr5Ze0Ao".into(),
        ),
        (
            "lowercase token",
            "the token is vk3hq8wmz2lpo9xr4tn6yb7cd5je1fu0ga".into(),
            "vk3hq8wmz2lpo9xr4tn6yb7cd5je1fu0ga".into(),
        ),
        (
            "key name with a hex value",
            "RAILS_MASTER_KEY=8c1f4e7a2b9d3f6a0e5c8b1d4f7a2e9c".into(),
            "8c1f4e7a2b9d3f6a0e5c8b1d4f7a2e9c".into(),
        ),
        (
            "key name with a plain value",
            "ENCRYPTION_KEY=Vb7Kq2Lx9Wm4".into(),
            "Vb7Kq2Lx9Wm4".into(),
        ),
        (
            "signing key name",
            "WEBHOOK_SIGNING_KEY=Hn5Tz8Qp3Rw6".into(),
            "Hn5Tz8Qp3Rw6".into(),
        ),
        (
            "camelCase key name in json",
            r#"{"encryptionKey": "Jd4Wm8Xq2Nc7"}"#.into(),
            "Jd4Wm8Xq2Nc7".into(),
        ),
        (
            "master key with a long word value",
            "MASTER_KEY=correcthorsebatterystaple".into(),
            "correcthorsebatterystaple".into(),
        ),
        (
            "session key name",
            "SESSION_KEY=Pz6Lw1Tk8Rb3".into(),
            "Pz6Lw1Tk8Rb3".into(),
        ),
        (
            "auth key name",
            "AUTH_KEY=Gc2Vn7Hx4Qm9".into(),
            "Gc2Vn7Hx4Qm9".into(),
        ),
        (
            "camelCase key name in yaml",
            "signingKey: Ws3Df8Jk1Lq6".into(),
            "Ws3Df8Jk1Lq6".into(),
        ),
        (
            "gh secret set --body",
            "gh secret set API_TOKEN --body Mq7Xc2Vb9Lk4".into(),
            "Mq7Xc2Vb9Lk4".into(),
        ),
        (
            "gh secret set -b",
            "gh secret set DEPLOY_PW -b Tr4Yh8Np2Wz6".into(),
            "Tr4Yh8Np2Wz6".into(),
        ),
        (
            "gh secret set quoted --body",
            "gh secret set NPM_AUTH --body \"Kd9Ls3 Fj7Qw1\" --repo org/app".into(),
            "Kd9Ls3 Fj7Qw1".into(),
        ),
        (
            "camelCase pass name",
            "dbPass=Lm3Nb8Vc5Xz1".into(),
            "Lm3Nb8Vc5Xz1".into(),
        ),
        (
            "camelCase pass name in yaml",
            "adminPass: Qe7Rt2Yu9Io4".into(),
            "Qe7Rt2Yu9Io4".into(),
        ),
        (
            "camelCase pass name in json",
            r#"{"dbPass": "Pa5Sd1Fg6Hj3"}"#.into(),
            "Pa5Sd1Fg6Hj3".into(),
        ),
        (
            "hyphenated pass name",
            "stringData:\n  db-pass: Zx8Cv4Bn2Mq7".into(),
            "Zx8Cv4Bn2Mq7".into(),
        ),
        (
            "docker config auth",
            r#"{"auths": {"https://index.docker.io/v1/": {"auth": "Y2k6cHc0TGs5VHE="}}}"#.into(),
            "Y2k6cHc0TGs5VHE=".into(),
        ),
        (
            "npmrc _auth",
            "//registry.example.com/:_auth=bnBtOlJ0NnlVOGlXcQ==".into(),
            "bnBtOlJ0NnlVOGlXcQ==".into(),
        ),
        (
            "docker login -p",
            "docker login -u deploy -p Vr8Ts3Qa6Lm1 registry.example.com".into(),
            "Vr8Ts3Qa6Lm1".into(),
        ),
        (
            "redis-cli -a",
            "redis-cli -h cache -a Kf2Jd7Hs4Gq9 ping".into(),
            "Kf2Jd7Hs4Gq9".into(),
        ),
        (
            "openssl -k",
            "openssl enc -aes-256-cbc -k Pw9Lm3Nx7Bv2 -in a -out b".into(),
            "Pw9Lm3Nx7Bv2".into(),
        ),
        (
            "openssl -passout pass:",
            "openssl pkcs12 -export -passout pass:Yh4Tg8Rf2Ed6 -out cert.p12".into(),
            "Yh4Tg8Rf2Ed6".into(),
        ),
        (
            "ssh-keygen -N",
            "ssh-keygen -t ed25519 -N Uj6Ik1Ol9Pm3 -f deploy_key".into(),
            "Uj6Ik1Ol9Pm3".into(),
        ),
        (
            "zip -P",
            "zip -P Qa2Ws7Ed4Rf9 backup.zip notes.txt".into(),
            "Qa2Ws7Ed4Rf9".into(),
        ),
        (
            "7z -p",
            "7z a -pTg5Yh1Uj8Ik3 backup.7z notes".into(),
            "Tg5Yh1Uj8Ik3".into(),
        ),
        (
            "htpasswd -b",
            "htpasswd -b .htpasswd admin Ol4Ik9Uj2Yh7".into(),
            "Ol4Ik9Uj2Yh7".into(),
        ),
        (
            "htpasswd -nb",
            "htpasswd -nbB admin Mn3Bv8Cx1Zl6".into(),
            "Mn3Bv8Cx1Zl6".into(),
        ),
        (
            "short lowercase key parameter",
            "GET https://maps.example.com/api/geocode?key=k3j9x2m8q4w7z1p5v6b0r".into(),
            "k3j9x2m8q4w7z1p5v6b0r".into(),
        ),
        (
            "url password with a slash",
            "git clone https://deploy:Ab3/Cd9Ef2Gh@git.example.com/app.git".into(),
            "Ab3/Cd9Ef2Gh".into(),
        ),
        (
            "hex token as the url user",
            "git clone https://4e7f1a9c2b6d8e3f5a0c7b1d9e2f4a6c8b0d2e4f@github.com/org/app.git"
                .into(),
            "4e7f1a9c2b6d8e3f5a0c7b1d9e2f4a6c8b0d2e4f".into(),
        ),
        (
            "html entities",
            "{&quot;password&quot;:&quot;Rk7Tm2Wq9Xz&quot;}".into(),
            "Rk7Tm2Wq9Xz".into(),
        ),
        (
            "hex escapes",
            r"printf '\x22password\x22:\x22Yt5Re1Wq8Lp\x22'".into(),
            "Yt5Re1Wq8Lp".into(),
        ),
        (
            "json escaped six times",
            (0..6).fold(r#"{"password":"Hb6Nm1Jk4Lz9"}"#.to_string(), |t, _| {
                serde_json::to_string(&t).unwrap()
            }),
            "Hb6Nm1Jk4Lz9".into(),
        ),
    ]
}

/// The eight-character pieces of `secret` found in `out`.
fn leaked(out: &str, secret: &str) -> Vec<String> {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() < 8 {
        return if out.contains(secret) {
            vec![secret.to_string()]
        } else {
            Vec::new()
        };
    }
    chars
        .windows(8)
        .map(|w| w.iter().collect::<String>())
        .filter(|p| out.contains(p.as_str()))
        .collect()
}

#[test]
fn every_secret_in_the_corpus_is_masked() {
    let mut failures = Vec::new();
    for (case, input, secret) in corpus() {
        let out = redact(&input);
        if !leaked(&out, &secret).is_empty() || !out.contains(MASK) {
            failures.push(format!("{case}: {out:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn known_formats_keep_a_short_prefix() {
    let out = redact(&anthropic_key());
    assert_eq!(out, format!("sk-a{MASK}"));
}

#[test]
fn masking_keeps_line_structure() {
    let text =
        "a\n-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nIBAAK\n-----END RSA PRIVATE KEY-----\nb";
    let out = redact(text);
    assert_eq!(out.lines().count(), text.lines().count());
    assert!(out.starts_with("a\n") && out.ends_with("\nb"));
}

#[test]
fn ordinary_text_is_left_alone() {
    let mut failures = Vec::new();
    for t in [
        "--- PASS: TestCompaction (0.02s)",
        "PWD=/Users/dev/code",
        "AUTHOR: Ada",
        "test result: ok. 40 passed; 0 failed",
        "src/components/SessionTimeline/VirtualList.svelte",
        "The API uses bearer tokens for every request.",
        "Make sure the tests pass, then commit.",
        "PASS: 12 tests, 0 failures",
        "set -x EDITOR nvim",
        "set -x PATH /usr/local/bin $PATH",
        "mkdir -p build/output && cargo test -p flightlog-core",
        "git push -u origin main",
        "https://github.com/rust-lang/rust/blob/master/compiler/rustc_middle/src/ty/mod.rs",
        "GET /api/v1/users/getUserProfileById2024/settings",
        "https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html",
        "checked out 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b at HEAD",
        "checksum = \"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\"",
        "<add key=\"Theme\" value=\"dark\" />",
        "pwd=/Users/dev/code",
        "\"max_tokens\": 64000, \"input_tokens\": 182345,",
        "{\"max_tokens\":64000}",
        "\u{1b}[32mtest result: ok\u{1b}[0m. 40 passed",
        "progress: 50% done, 100%",
        "Replace <token> with your key, then run it.",
        "docker run -u 1000:1000 app",
        "primaryKey: id",
        "KEY=value",
        "sortKey: createdAt",
        "dataKey=\"monthlyRevenue\"",
        "\"token_uri\": \"https://oauth2.example.com/token\"",
        "tokenizer: cl100k_base",
        "\"token_type\": \"Bearer\"",
        "secretName: db-credentials",
        "credentials: \"same-origin\"",
        "pass = good",
        "/nix/store/1b9p07z77phvv2hf6gm9f28syp7bbmz3-hello-2.12.1/bin/hello",
        "\"id\": \"msg_01XFDUDYJgAACzvnptvVoYEL\"",
        "request-id: req_011CQ8Nz5Pw2KdRf7TbLm3Vx",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGq8Zx3Lw9Vb2Nm7Kd5Rt8Hy1Mf4Pg6Cj0AeQw dev@laptop",
        "example.com/mod v1.2.3 h1:Zq3Lx9Vb2Nw7Kd5Rt8Hy1Mf4Pg6Cj0AeQwEr7Ty6Uiw=",
        "\"integrity\": \"sha512-Zq3Lx9Vb2Nw7Kd5Rt8Hy1Mf4Pg6Cj0AeQwEr7Ty6Ui5Op4As3Df2Gh1Jk8Lz0Xc9VbNm1Qw2Er3Ty4Ui5Op6As7Df8Gh==\"",
        "<img src=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAOklEQVR4nGNgGAWjYBSMglEwCkbBKBgFo2AUjIJRMApGwSgYBaNgFIyCUTAKRsEoGAWjYBSMglEwCkYBAF3oAbF2gIHMAAAAAElFTkSuQmCC\">",
        "{\"type\": \"base64\", \"media_type\": \"image/png\", \"data\": \"iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAOklEQVR4nGNgGAWjYBSMglEwCkbBKBgFo2AUjIJRMApGwSgYBaNgFIyCUTAKRsEoGAWjYBSMglEwCkYBAF3oAbF2gIHMAAAAAElFTkSuQmCC\"}",
    ] {
        let out = redact(t);
        if out != t {
            failures.push(format!("{t:?} became {out:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

proptest! {
    /// A secret in random text, cut at any point, never shows once masked.
    /// Half the cuts land inside the secret's line.
    #[test]
    fn truncation_never_reveals_a_secret(
        before in "[a-z \n.]{0,40}",
        sep in "[ \n]",
        after in "[a-z \n.]{0,40}",
        pick in any::<prop::sample::Index>(),
        at in any::<prop::sample::Index>(),
        in_secret in any::<bool>(),
    ) {
        let corpus = corpus();
        let (_, secret_line, secret) = &corpus[pick.index(corpus.len())];
        let text = format!("{before}{sep}{secret_line}{after}");
        let cut = if in_secret {
            let start = before.chars().count() + 1;
            start + at.index(secret_line.chars().count() + 1)
        } else {
            at.index(text.chars().count() + 1)
        };
        let out = redact(truncate_clear_of_secrets(&text, cut));
        let bad = leaked(&out, secret);
        prop_assert!(bad.is_empty(), "{bad:?} survived in {out:?}");
    }
}

const CWD: &str = "/home/dev/vault";

/// Writes Claude Code sessions, one file each, and indexes them.
async fn index_sessions(sessions: &[(&str, Vec<serde_json::Value>)]) -> Index {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-vault");
    std::fs::create_dir_all(&project).unwrap();
    for (id, lines) in sessions {
        let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(project.join(format!("{id}.jsonl")), body).unwrap();
    }
    let index = Index::in_memory().await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();
    index
}

fn prompt(sid: &str, n: u32, text: &str) -> serde_json::Value {
    json!({
        "type": "user", "sessionId": sid, "cwd": CWD, "uuid": format!("{sid}-u{n}"),
        "timestamp": format!("2026-01-01T00:00:{n:02}Z"),
        "message": {"role": "user", "content": text}
    })
}

fn tool_call(sid: &str, n: u32, name: &str, input: serde_json::Value) -> serde_json::Value {
    json!({
        "type": "assistant", "sessionId": sid, "cwd": CWD, "uuid": format!("{sid}-u{n}"),
        "timestamp": format!("2026-01-01T00:00:{n:02}Z"),
        "message": {"id": format!("{sid}-m{n}"), "role": "assistant", "model": "claude-opus-5-5",
          "content": [{"type": "tool_use", "id": format!("{sid}-t{n}"), "name": name, "input": input}],
          "usage": {"input_tokens": 1, "output_tokens": 1}}
    })
}

fn tool_result(
    sid: &str,
    n: u32,
    call: u32,
    output: &str,
    extra: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut v = json!({
        "type": "user", "sessionId": sid, "cwd": CWD, "uuid": format!("{sid}-u{n}"),
        "timestamp": format!("2026-01-01T00:00:{n:02}Z"),
        "message": {"role": "user", "content": [
          {"type": "tool_result", "tool_use_id": format!("{sid}-t{call}"), "content": output}
        ]}
    });
    if let Some(e) = extra {
        v["toolUseResult"] = e;
    }
    v
}

/// Words worth searching for in `input`: every word with a letter or digit,
/// and the first six characters of the indexed word the secret starts in.
/// That word can begin before the secret, as in `-pGv4Jm8` or `\x1b[1mFa9Wp3`.
fn search_terms(input: &str, secret: &str) -> Vec<String> {
    let mut terms: Vec<String> = input
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(str::to_string)
        .collect();
    let at = input.find(secret).unwrap_or(0);
    let start = input[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_alphanumeric())
        .last()
        .map_or(at, |(i, _)| i);
    let frag: String = input[start..]
        .chars()
        .skip_while(|c| !c.is_ascii_alphanumeric())
        .take_while(char::is_ascii_alphanumeric)
        .take(6)
        .collect();
    if !frag.is_empty() {
        terms.push(frag);
    }
    terms
}

#[tokio::test]
async fn search_snippets_never_contain_secrets() {
    let corpus = corpus();
    let filler =
        "we looked at the config and then the deploy notes and the shell history for the service";
    let sessions: Vec<(String, Vec<serde_json::Value>)> = corpus
        .iter()
        .enumerate()
        .map(|(i, (_, input, _))| {
            let sid = format!("s{i:02}");
            let lines = vec![
                prompt(&sid, 1, input),
                prompt(&sid, 2, &format!("{filler} {input} {filler}")),
                tool_call(
                    &sid,
                    3,
                    "Bash",
                    json!({"command": format!("echo '{input}'")}),
                ),
                tool_result(&sid, 4, 3, &format!("{filler}\n{input}\n{filler}"), None),
            ];
            (sid, lines)
        })
        .collect();
    let refs: Vec<(&str, Vec<serde_json::Value>)> = sessions
        .iter()
        .map(|(id, l)| (id.as_str(), l.clone()))
        .collect();
    let index = index_sessions(&refs).await;

    let mut failures = Vec::new();
    for (case, input, secret) in &corpus {
        for term in search_terms(input, secret) {
            let hits = index.search(&term, 50, false).await.unwrap();
            if hits.is_empty() {
                failures.push(format!("{case}: no hits for {term:?}"));
            }
            for h in hits {
                for (_, _, any_secret) in &corpus {
                    for shown in [&h.snippet, &h.title] {
                        if !leaked(shown, any_secret).is_empty() {
                            failures.push(format!("{case}: {shown:?}"));
                        }
                    }
                }
            }
        }
    }
    failures.sort();
    failures.dedup();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[tokio::test]
async fn search_snippets_keep_highlights_and_reveal() {
    let key = anthropic_key();
    let index = index_sessions(&[(
        "h1",
        vec![prompt("h1", 1, &format!("please deploy with {key} today"))],
    )])
    .await;
    let hits = index.search("deploy", 10, false).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].snippet,
        format!("please \u{E000}deploy\u{E001} with sk-a{MASK} today")
    );
    let hits = index.search("api03", 10, false).await.unwrap();
    assert_eq!(
        hits[0].snippet,
        format!("please deploy with \u{E000}sk-a{MASK}\u{E001} today")
    );
    let hits = index.search("api03", 10, true).await.unwrap();
    assert!(hits[0].snippet.contains("\u{E000}api03\u{E001}"));
    assert!(hits[0].snippet.contains(&key[13..]));
}

#[tokio::test]
async fn session_titles_never_contain_secrets() {
    let pw = "correct horse battery staple is the one for the staging database";
    let index = index_sessions(&[(
        "t1",
        vec![prompt("t1", 1, &format!("PASSWORD=\"{pw}\" deploy it"))],
    )])
    .await;
    let s = index.session("claude_code:t1", false).await.unwrap();
    assert!(leaked(&s.title, pw).is_empty(), "{}", s.title);
}

#[tokio::test]
async fn tool_input_with_escaped_json_is_masked_in_the_detail_pane() {
    let lower = "vk3hq8wmz2lpo9xr4tn6yb";
    let inner = json!({"api_key": lower}).to_string();
    let index = index_sessions(&[(
        "j1",
        vec![
            tool_call("j1", 1, "mcp__db__query", json!({"config": inner})),
            tool_result("j1", 2, 1, "ok", None),
        ],
    )])
    .await;
    let rows = index.timeline("claude_code:j1", false).await.unwrap();
    let detail = index
        .event_detail("claude_code:j1", rows[0].seq, false)
        .await
        .unwrap();
    assert!(!detail.body.contains(lower), "{}", detail.body);
    assert!(detail.redacted);
}

#[tokio::test]
async fn diffs_mask_a_private_key_on_every_line() {
    let body = pem_body();
    let content = format!(
        "-----BEGIN RSA {}-----\n{}\n-----END RSA {}-----\n",
        "PRIVATE KEY",
        body.join("\n"),
        "PRIVATE KEY"
    );
    let path = format!("{CWD}/deploy.pem");
    let index = index_sessions(&[(
        "d1",
        vec![
            tool_call(
                "d1",
                1,
                "Write",
                json!({"file_path": path, "content": content}),
            ),
            tool_result(
                "d1",
                2,
                1,
                "File created",
                Some(
                    json!({"type": "create", "filePath": path, "content": content, "structuredPatch": []}),
                ),
            ),
        ],
    )])
    .await;
    let edits = index.edits("claude_code:d1", false).await.unwrap();
    assert_eq!(edits.len(), 1);
    let lines: Vec<&str> = edits[0].hunks[0]
        .lines
        .iter()
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(lines.len(), body.len() + 2);
    let shown: Vec<&&str> = lines
        .iter()
        .filter(|l| body.iter().any(|b| b == **l))
        .collect();
    assert!(shown.is_empty(), "{shown:?}");

    let detail = index
        .event_detail("claude_code:d1", edits[0].call_seq.unwrap(), false)
        .await
        .unwrap();
    assert!(detail.redacted);
    for l in &detail.edits[0].hunks[0].lines {
        assert!(!body.contains(&l.text), "{}", l.text);
    }
}

/// A session whose texts put a length limit a few characters into a key.
async fn cut_session() -> (Index, String) {
    let key = anthropic_key();
    let index = index_sessions(&[(
        "c1",
        vec![
            prompt("c1", 1, &format!("{} {key}", "a".repeat(285))),
            tool_call("c1", 2, "Bash", json!({"command": "cat notes"})),
            tool_result("c1", 3, 2, &format!("{} {key}", "b".repeat(3985)), None),
            tool_call("c1", 4, "Bash", json!({"command": "cat more"})),
            tool_result("c1", 5, 4, &format!("{} {key}", "c ".repeat(8185)), None),
        ],
    )])
    .await;
    (index, key)
}

#[tokio::test]
async fn timeline_previews_mask_before_cutting() {
    let (index, key) = cut_session().await;
    for r in index.timeline("claude_code:c1", false).await.unwrap() {
        assert!(leaked(&r.text, &key).is_empty(), "{}", r.text);
    }
}

#[tokio::test]
async fn export_masks_before_cutting() {
    let (index, key) = cut_session().await;
    let md = export_markdown(&index, "claude_code:c1", false)
        .await
        .unwrap();
    assert!(leaked(&md, &key).is_empty(), "{:?}", leaked(&md, &key));
}

#[tokio::test]
async fn search_text_is_cut_clear_of_secrets() {
    let (index, key) = cut_session().await;
    for term in ["api03", "Zx9Qw8"] {
        for h in index.search(term, 10, false).await.unwrap() {
            assert!(leaked(&h.snippet, &key).is_empty(), "{}", h.snippet);
        }
    }
}

#[test]
fn a_cut_that_drops_the_closing_quote_still_masks_the_value() {
    let text = "\na\nPASSWORD=\"correct horse battery staple\"";
    let out = redact(truncate_clear_of_secrets(text, 41));
    let bad = leaked(&out, "correct horse battery staple");
    assert!(bad.is_empty(), "{bad:?} survived in {out:?}");
}

#[test]
fn an_unclosed_quoted_value_is_masked() {
    for text in [
        "PASSWORD=\"correct horse battery staple",
        "password: 'correct horse battery staple\nnext line",
        r#"{\"api_key\": \"correct horse battery staple"#,
    ] {
        let out = redact(text);
        let bad = leaked(&out, "correct horse battery staple");
        assert!(bad.is_empty(), "{bad:?} survived in {out:?}");
    }
}

#[tokio::test]
async fn session_metadata_and_edit_paths_are_masked() {
    let dir_token = s(&["ghp_", "Mx4Rt8Vb2Nq6Lp1Zs9Kd3Wf7Hc5Jy0Ae2Gu8"]);
    let branch_token = s(&["ghp_", "Pw7Ks3Dn9Fb1Xq5Tz2Lm8Vc4Hr6Ya0Je4Gu8"]);
    let path_token = "Tq8Wd3Xk6Pz1Rn5Mb9Vc2Hy4";
    let cwd = format!("/home/dev/{dir_token}");
    let path = format!("/srv/vault/keys/{path_token}/cert.pem");
    let base = |n: u32| {
        json!({
            "sessionId": "m1", "cwd": cwd, "gitBranch": format!("fix/{branch_token}"),
            "uuid": format!("m1-u{n}"), "timestamp": format!("2026-01-01T00:00:{n:02}Z"),
        })
    };
    let mut p = base(1);
    p["type"] = json!("user");
    p["message"] = json!({"role": "user", "content": "rotate the deploy cert"});
    let mut call = base(2);
    call["type"] = json!("assistant");
    call["message"] = json!({"id": "m1-m2", "role": "assistant", "model": "claude-opus-5-5",
        "content": [{"type": "tool_use", "id": "m1-t2", "name": "Write",
            "input": {"file_path": path, "content": "x\n"}}],
        "usage": {"input_tokens": 1, "output_tokens": 1}});
    let mut result = base(3);
    result["type"] = json!("user");
    result["message"] = json!({"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": "m1-t2", "content": "File created"}]});
    result["toolUseResult"] =
        json!({"type": "create", "filePath": path, "content": "x\n", "structuredPatch": []});

    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    let body: String = [p, call, result].iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(project.join("m1.jsonl"), body).unwrap();
    let index = Index::in_memory().await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();

    let secrets = [dir_token.as_str(), branch_token.as_str(), path_token];
    let check = |what: &str, shown: &str| {
        for secret in secrets {
            let bad = leaked(shown, secret);
            assert!(bad.is_empty(), "{what}: {bad:?} in {shown:?}");
        }
    };
    let session = index.session("claude_code:m1", false).await.unwrap();
    check("project", &session.project);
    check("cwd", session.cwd.as_deref().unwrap_or_default());
    check("branch", session.git_branch.as_deref().unwrap_or_default());
    let listed = index
        .list_sessions(&Default::default(), false)
        .await
        .unwrap();
    check("listed project", &listed[0].project);
    for h in index.search("deploy", 10, false).await.unwrap() {
        check("hit project", &h.project);
    }
    let edits = index.edits("claude_code:m1", false).await.unwrap();
    check("edit path", &edits[0].path);
    let detail = index
        .event_detail("claude_code:m1", edits[0].call_seq.unwrap(), false)
        .await
        .unwrap();
    check("detail edit path", &detail.edits[0].path);

    let revealed = index.session("claude_code:m1", true).await.unwrap();
    assert_eq!(revealed.cwd.as_deref(), Some(cwd.as_str()));
    let edits = index.edits("claude_code:m1", true).await.unwrap();
    assert_eq!(edits[0].path, path);
}

/// Two thousand YAML block keys, each nested in the one before.
fn nested_yaml_keys(name: &str) -> String {
    (0..2000)
        .map(|i| format!("{}k{i}_{name}: |\n", " ".repeat(i)))
        .collect()
}

/// The text is about 2 MB, so every check takes a while in a debug build. The
/// bound is against the same text with names no check looks under.
#[test]
fn nested_yaml_block_keys_take_linear_time() {
    let timed = |text: &str| {
        let started = std::time::Instant::now();
        let out = redact(text);
        (out, started.elapsed())
    };
    let (_, plain) = timed(&nested_yaml_keys("plain"));
    let (out, took) = timed(&nested_yaml_keys("secret"));
    assert!(out.starts_with("k0_secret: |\n "), "{}", &out[..40]);
    assert!(!out.contains("k1999_secret"));
    assert!(
        took < plain * 3 + std::time::Duration::from_millis(200),
        "{took:?} against {plain:?}"
    );
}
