//! Detects test runs in shell commands and reads their result.
//!
//! A run is marked pass or fail only when the output says so in a form the
//! runner prints. Exit codes alone aren't trusted, because a command like
//! `cargo test | tail` hides them.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::re;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TestStatus {
    Pass,
    Fail,
}

impl TestStatus {
    /// The value stored in the index.
    pub fn as_str(self) -> &'static str {
        match self {
            TestStatus::Pass => "pass",
            TestStatus::Fail => "fail",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pass" => Some(TestStatus::Pass),
            "fail" => Some(TestStatus::Fail),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TestRun {
    pub status: TestStatus,
    pub passed: u32,
    pub failed: u32,
}

static COMMAND: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?x)
        \b(?:cargo\s+(?:test|nextest)|go\s+test|pytest|py\.test|python\s+-m\s+(?:pytest|unittest)
        |vitest|jest|mocha|rspec|phpunit|dotnet\s+test|mix\s+test|swift\s+test|ctest
        |(?:npm|pnpm|yarn|bun)\s+(?:run\s+)?test\b|bun\s+test|deno\s+test|gradle\w*\s+test|mvn\s+test)")
});

/// `cargo test`: `test result: ok. 12 passed; 0 failed;`
static CARGO: LazyLock<Regex> =
    LazyLock::new(|| re(r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed"));
/// vitest and jest: `Tests  3 failed | 41 passed (44)` or `Tests: 1 failed, 9 passed, 10 total`
static JS_TESTS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*Tests:?\s+(.*)$"));
/// pytest: `==== 2 failed, 40 passed in 1.2s ====`
static PYTEST: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)^=+ (.*?(?:passed|failed|error).*?) in [\d.]+s"));
static COUNT: LazyLock<Regex> = LazyLock::new(|| re(r"(\d+) (passed|failed|errors?)"));
/// go test: `ok  \tpkg\t0.1s` or `FAIL\tpkg` or `--- FAIL:`
static GO_FAIL: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^(?:FAIL\b|--- FAIL:)"));
static GO_OK: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^ok\s+\S+"));

pub fn is_test_command(command: &str) -> bool {
    COMMAND.is_match(command)
}

fn counts(summary: &str) -> (u32, u32) {
    let mut passed = 0;
    let mut failed = 0;
    for c in COUNT.captures_iter(summary) {
        let n: u32 = c[1].parse().unwrap_or(0);
        if &c[2] == "passed" {
            passed += n;
        } else {
            failed += n;
        }
    }
    (passed, failed)
}

fn from_counts(passed: u32, failed: u32) -> Option<TestRun> {
    if passed == 0 && failed == 0 {
        return None;
    }
    let status = if failed > 0 {
        TestStatus::Fail
    } else {
        TestStatus::Pass
    };
    Some(TestRun {
        status,
        passed,
        failed,
    })
}

/// Reads a test result from a command and its output, when the command is a
/// test run and the output makes the result clear.
pub fn detect(command: &str, output: &str) -> Option<TestRun> {
    if !is_test_command(command) {
        return None;
    }
    let cargo: Vec<_> = CARGO.captures_iter(output).collect();
    if !cargo.is_empty() {
        let (mut passed, mut failed) = (0u32, 0u32);
        for c in &cargo {
            passed += c[2].parse::<u32>().unwrap_or(0);
            failed += c[3].parse::<u32>().unwrap_or(0);
        }
        let any_failed = cargo.iter().any(|c| &c[1] == "FAILED");
        let status = if any_failed || failed > 0 {
            TestStatus::Fail
        } else {
            TestStatus::Pass
        };
        return Some(TestRun {
            status,
            passed,
            failed,
        });
    }
    if let Some(c) = JS_TESTS.captures_iter(output).last() {
        let (p, f) = counts(&c[1]);
        if let Some(run) = from_counts(p, f) {
            return Some(run);
        }
    }
    if let Some(c) = PYTEST.captures_iter(output).last() {
        let (p, f) = counts(&c[1]);
        if let Some(run) = from_counts(p, f) {
            return Some(run);
        }
    }
    if command.contains("go test") {
        if GO_FAIL.is_match(output) {
            return Some(TestRun {
                status: TestStatus::Fail,
                passed: 0,
                failed: 1,
            });
        }
        let ok = crate::source::sat_u32(GO_OK.find_iter(output).count());
        if ok > 0 {
            return Some(TestRun {
                status: TestStatus::Pass,
                passed: ok,
                failed: 0,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_pass_and_fail() {
        let out = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored\n\ntest result: ok. 2 passed; 0 failed;";
        assert_eq!(
            detect("cargo test", out),
            Some(TestRun {
                status: TestStatus::Pass,
                passed: 5,
                failed: 0
            })
        );
        let out = "test result: FAILED. 4 passed; 1 failed; 0 ignored";
        assert_eq!(
            detect("cargo test -p core", out).unwrap().status,
            TestStatus::Fail
        );
    }

    #[test]
    fn vitest_and_jest() {
        let out = " Test Files  1 failed | 4 passed (5)\n      Tests  2 failed | 41 passed (43)\n";
        assert_eq!(
            detect("npx vitest run src/lib", out),
            Some(TestRun {
                status: TestStatus::Fail,
                passed: 41,
                failed: 2
            })
        );
        let out = "Tests:       10 passed, 10 total";
        assert_eq!(detect("npm test", out).unwrap().status, TestStatus::Pass);
    }

    #[test]
    fn pytest_summary() {
        let out = "....F\n===== 1 failed, 4 passed in 0.32s =====";
        assert_eq!(
            detect("python -m pytest -q", out),
            Some(TestRun {
                status: TestStatus::Fail,
                passed: 4,
                failed: 1
            })
        );
    }

    #[test]
    fn go_test() {
        assert_eq!(
            detect(
                "go test ./...",
                "ok  \tgithub.com/x/kv\t0.2s\nok  \tgithub.com/x/kv/wal\t0.1s"
            )
            .unwrap()
            .passed,
            2
        );
        assert_eq!(
            detect("go test ./...", "--- FAIL: TestGet (0.00s)\nFAIL")
                .unwrap()
                .status,
            TestStatus::Fail
        );
    }

    #[test]
    fn unclear_output_is_not_a_result() {
        assert_eq!(
            detect("cargo test", "error[E0425]: cannot find value `x`"),
            None
        );
        assert_eq!(
            detect("ls -la", "test result: ok. 3 passed; 0 failed"),
            None
        );
    }
}
