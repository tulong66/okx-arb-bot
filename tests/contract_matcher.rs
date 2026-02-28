use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct MatcherCase {
    question: String,
    expect_is_btc_1h: bool,
    expect_tenor_minutes: Option<i64>,
    note: String,
}

#[test]
fn btc_1h_matcher_contract() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("btc_1h_matcher_cases.json");

    let raw = std::fs::read_to_string(&fixture)
        .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", fixture.display()));
    let cases: Vec<MatcherCase> = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse fixture {}: {e}", fixture.display()));

    assert!(
        !cases.is_empty(),
        "fixture {} must contain at least one case",
        fixture.display()
    );

    for (idx, case) in cases.iter().enumerate() {
        let got = okx_arb_bot::matcher::match_btc_1h(&case.question);
        assert_eq!(
            got.is_btc_1h, case.expect_is_btc_1h,
            "is_btc_1h mismatch at case #{idx} ({}) question={:?}",
            case.note, case.question
        );
        assert_eq!(
            got.tenor_minutes, case.expect_tenor_minutes,
            "tenor_minutes mismatch at case #{idx} ({}) question={:?}",
            case.note, case.question
        );
    }
}
