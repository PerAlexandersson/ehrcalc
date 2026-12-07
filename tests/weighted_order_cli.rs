//! Exercise weighted order polytopes through the installed command interface.

use serde_json::{json, Value};
use std::process::{Command, Output};

fn order(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ehrcalc"))
        .args(["order", "--antichain", "3", "--format", "json"])
        .args(args)
        .output()
        .unwrap()
}

fn result(args: &[&str]) -> Value {
    let output = order(args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn weighted_antichain_cli_contract() {
    let data = result(&["--weight-polynomial", "x0*x1^2"]);
    assert_eq!(data["hstar"], json!(["0", "2", "31", "63", "23", "1", "0"]));
    assert_eq!(data["weight_integral"], "1/6");
    assert_eq!(
        data["weight"],
        json!([{"coefficient":"1","exponents":[[0,1],[1,2]]}])
    );
    assert_eq!(data["dimension"], 3);
    assert_eq!(data["elements"], 3);
    assert_eq!(data["weight_degree"], 3);
    assert_eq!(data["declared_degree"], 6);
    assert_eq!(data["method"], "ideals");
    // The cube factors give (n+1) * n(n+1)/2 * n(n+1)(2n+1)/6.
    assert_eq!(
        data["ehrhart_power"],
        json!(["0", "0", "1/12", "5/12", "3/4", "7/12", "1/6"])
    );
    assert_eq!(
        data,
        result(&["--method", "ideals", "--weight-exponents", "1,2,0"])
    );
    // Frontier, and auto after an exhausted ideal budget, give the same series.
    for args in [
        &["--method", "frontier", "--weight-polynomial", "x0*x1^2"][..],
        &["--max-states", "1", "--weight-polynomial", "x0*x1^2"][..],
    ] {
        let mut other = result(args);
        assert_eq!(other["method"], "frontier");
        other["method"] = data["method"].clone();
        assert_eq!(other, data);
    }
    assert_eq!(
        result(&["--weight-polynomial", "2*x0"]),
        result(&["--weight-exponents", "1,0,0", "--weight-exponents", "1,0,0"])
    );

    for (args, message) in [
        (vec!["--weight-polynomial", "x3"], "vertex range"),
        (vec!["--weight-exponents", "1"], "expected 3"),
        (
            vec!["--weight-polynomial", "1", "--weight-exponents", "0,0,0"],
            "cannot be used with",
        ),
        (
            vec!["--weight-exponents", "0,0,0", "--emit-constraints"],
            "cannot be used with",
        ),
        (
            vec![
                "--weight-polynomial",
                "1",
                "--method",
                "ideals",
                "--max-states",
                "0",
            ],
            "limit of 0 states",
        ),
    ] {
        let output = order(&args);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{output:?}"
        );
    }
}
