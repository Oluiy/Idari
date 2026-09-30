//! Tests for `testcode.rs`.

use super::is_test_code;

#[test]
fn recognises_each_languages_convention() {
    for (file, qualified) in [
        ("internal/store/db_test.go", "internal/store.TestOpen"),
        ("pkg/test_billing.py", "pkg.test_billing.test_charge"),
        ("web/src/format.test.ts", "web/src/format.round"),
        ("src/test/java/a/FooTest.java", "a.FooTest.checks"),
        ("Billing.Tests/ChargeTests.cs", "Billing.ChargeTests.Works"),
        ("src/cli/drill.rs", "crate::cli::drill.tests.dummy"),
        ("tests/integration.rs", "crate::integration.run"),
        (
            "testdata/ts-esm/src/rules.ts",
            "testdata/ts-esm/src/rules.RULES",
        ),
    ] {
        assert!(is_test_code(file, qualified), "{file}");
    }
}

#[test]
fn leaves_production_code_alone() {
    for (file, qualified) in [
        ("src/latest.rs", "crate::latest.fetch"),
        ("src/contest/score.py", "contest.score.total"),
        ("src/cli/drill.rs", "crate::cli::drill.run_dump"),
        ("app/Attestation.java", "app.Attestation.verify"),
    ] {
        assert!(!is_test_code(file, qualified), "{file}");
    }
}
