//! Exact weighted order-polytope fixtures, extension-count cost model and reference methods.
//! Run with --self-check, or use run_weighted_order_benchmark.py for bounded timings.
use clap::{Parser, ValueEnum};
use ehrcalc::exact::EhrhartPolynomial;
use ehrcalc_foundations::{
    poset::{OrderPolytopeMonomialWeight, OrderPolytopePolynomialWeight, Poset},
    Partition,
};
use num_bigint::BigInt;
use num_traits::{One, Zero};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, ValueEnum)]
enum Suite {
    Small,
    Paper,
    Large,
}

#[derive(Parser)]
struct Args {
    #[arg(long)]
    self_check: bool,
    /// Print case metadata, including exact work estimates, without timing a method.
    #[arg(long)]
    list: bool,
    #[arg(long, value_enum, default_value = "paper")]
    suite: Suite,
    #[arg(long)]
    case: Option<String>,
    #[arg(long)]
    weight: Option<String>,
    /// ideal (weighted order-ideal program), unweighted (constant one only) or brute (at most six elements).
    #[arg(long, default_value = "unweighted")]
    method: String,
}

// Factors are zero-based labels, repeated for powers. All fixtures have degree <= 4.
type Weight = Vec<(i32, Vec<usize>)>;

struct Case {
    name: String,
    poset: Poset,
    extensions: BigInt,
    ideals: usize,
    weight_name: &'static str,
    weight: Weight,
}

impl Case {
    fn degree(&self) -> usize {
        self.weight.iter().map(|(_, v)| v.len()).max().unwrap_or(0)
    }

    fn metadata(&self) -> Value {
        json!({"name":self.name, "weight":self.weight_name, "n":self.poset.num_elements(),
            "s":self.degree(), "ideals":self.ideals, "covers":self.poset.covers(), "terms":self.weight,
            "linear_extensions":self.extensions.to_string(),
            "extension_subset_work":(&self.extensions << self.degree()).to_string()})
    }
}

fn parent_masks(poset: &Poset) -> Vec<u32> {
    assert!(poset.num_elements() <= 30);
    let mut parents = vec![0; poset.num_elements()];
    for &(a, b) in poset.covers() {
        parents[b] |= 1 << a;
    }
    parents
}

// Every reachable set of remaining vertices is the complement of an order ideal.
fn extension_count(parents: &[u32], remaining: u32, memo: &mut HashMap<u32, BigInt>) -> BigInt {
    if remaining == 0 {
        return BigInt::one();
    }
    if let Some(count) = memo.get(&remaining) {
        return count.clone();
    }
    let mut count = BigInt::zero();
    for (v, &mask) in parents.iter().enumerate() {
        let bit = 1 << v;
        if remaining & bit != 0 && remaining & mask == 0 {
            count += extension_count(parents, remaining ^ bit, memo);
        }
    }
    memo.insert(remaining, count.clone());
    count
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 32) as usize) % n
    }

    fn poset(&mut self, n: usize) -> Poset {
        let mut edges = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                if self.below(2) == 1 {
                    edges.push((i, j));
                }
            }
        }
        Poset::new(n, &edges).to_hasse_diagram()
    }
}

fn paper_weights() -> Vec<(&'static str, Weight)> {
    vec![
        ("w1", vec![(1, vec![0, 0]), (-4, vec![0, 2]), (3, vec![1])]),
        (
            "w2",
            vec![
                (-3, vec![0, 1, 1, 2]),
                (-5, vec![1, 1, 1, 2]),
                (1, vec![0, 1, 1]),
                (-2, vec![0, 0]),
                (3, vec![2]),
                (1, vec![]),
            ],
        ),
    ]
}

fn cases(suite: Suite, name_filter: Option<&str>) -> Vec<Case> {
    let mut result = Vec::new();
    let mut add = |name: String, poset: Poset, mut weights: Vec<(&'static str, Weight)>| {
        if name_filter.is_some_and(|filter| filter != name) {
            return;
        }
        let n = poset.num_elements();
        let mut memo = HashMap::new();
        let extensions = extension_count(&parent_masks(&poset), (1 << n) - 1, &mut memo);
        let ideals = memo.len() + 1; // The empty remainder is the uncached base case.
        if matches!(suite, Suite::Paper) && extensions >= BigInt::from(100_000) {
            return;
        }
        weights.push(("one", vec![(1, vec![])]));
        for (weight_name, weight) in weights {
            result.push(Case {
                name: name.clone(),
                poset: poset.clone(),
                extensions: extensions.clone(),
                ideals,
                weight_name,
                weight,
            });
        }
    };
    match suite {
        Suite::Paper => {
            let mut rng = Random(0x2611_4001_6005);
            for i in 1..=30 {
                add(format!("paper-{i:02}"), rng.poset(15), paper_weights());
            }
        }
        Suite::Large => {
            let spread = |n: usize| {
                let mut weights = paper_weights();
                weights.push((
                    "spread",
                    vec![(1, vec![0, (n - 1) / 3, 2 * (n - 1) / 3, n - 1])],
                ));
                weights
            };
            for (rows, cols) in [(4, 5), (4, 6), (5, 5), (5, 6)] {
                let shape = Partition::new(vec![cols as u32; rows]);
                add(
                    format!("rectangle-{rows}x{cols}"),
                    Poset::from_shape(&shape),
                    spread(rows * cols),
                );
            }
            for n in [15, 20, 24] {
                add(format!("fence-{n}"), Poset::fence(n), spread(n));
            }
        }
        Suite::Small => {
            let mut rng = Random(0x2611_4001_6004);
            for i in 0..30 {
                let n = i % 6 + 1;
                let poset = rng.poset(n);
                let degree = rng.below(5);
                let factors = (0..degree).map(|_| rng.below(n)).collect();
                let mut weights = vec![("monomial", vec![(1, factors)])];
                if n == 4 {
                    weights.extend(paper_weights());
                }
                add(format!("small-{:02}", i + 1), poset, weights);
            }
            add(
                "descending-chain-2".into(),
                Poset::new(2, &[(1, 0)]),
                vec![("one-minus-2x0", vec![(1, vec![]), (-2, vec![0])])],
            );
            add(
                "antichain-3".into(),
                Poset::antichain(3),
                vec![("xy2", vec![(1, vec![0, 1, 1])])],
            );
        }
    }
    result
}

// Assign by original label. Each cover bounds its second assigned endpoint.
fn map_sum(poset: &Poset, v: usize, weight: &Weight, m: usize, values: &mut [usize]) -> BigInt {
    if v == values.len() {
        return weight
            .iter()
            .map(|(coefficient, factors)| {
                factors
                    .iter()
                    .fold(BigInt::from(*coefficient), |term, &i| term * values[i])
            })
            .sum();
    }
    let mut lower = 0;
    let mut upper = m;
    for &(a, b) in poset.covers() {
        if b == v && a < v {
            lower = lower.max(values[a]);
        } else if a == v && b < v {
            upper = upper.min(values[b]);
        }
    }
    let mut sum = BigInt::zero();
    for value in lower..=upper {
        values[v] = value;
        sum += map_sum(poset, v + 1, weight, m, values);
    }
    sum
}

fn brute(case: &Case) -> Result<Vec<BigInt>, String> {
    let n = case.poset.num_elements();
    if n > 6 {
        return Err("brute force is limited to at most six elements".into());
    }
    let degree = n + case.degree();
    let mut assignment = vec![0; n];
    let values = (0..=degree)
        .map(|m| map_sum(&case.poset, 0, &case.weight, m, &mut assignment))
        .collect::<Vec<_>>();
    Ok(EhrhartPolynomial::from_values(degree, &values)?
        .to_hstar()?
        .coeffs()
        .to_vec())
}

fn unweighted(case: &Case) -> Result<Vec<BigInt>, String> {
    if case.weight_name != "one" {
        return Err("unweighted computes the constant-one control only".into());
    }
    let mut hstar = case
        .poset
        .p_eulerian_polynomial_ideal_dp(None)
        .map_err(|e| e.to_string())?;
    hstar.resize(case.poset.num_elements() + 1, BigInt::zero());
    Ok(hstar)
}

// Our weighted order-ideal program (`Poset::weighted_order_polytope_hstar_ideal_dp`).
fn ideal(case: &Case) -> Result<Vec<BigInt>, String> {
    let monomials = case
        .weight
        .iter()
        .map(|(coefficient, factors)| {
            OrderPolytopeMonomialWeight::new(
                BigInt::from(*coefficient),
                factors.iter().map(|&v| (v, 1)).collect(),
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let weight = OrderPolytopePolynomialWeight::new(monomials).map_err(|e| e.to_string())?;
    let mut hstar = case
        .poset
        .weighted_order_polytope_hstar_ideal_dp(&weight, None)
        .map_err(|e| e.to_string())?
        .hstar;
    hstar.resize(
        case.poset.num_elements() + case.degree() + 1,
        BigInt::zero(),
    );
    Ok(hstar)
}

fn evaluate(method: &str, case: &Case) -> Result<Vec<BigInt>, String> {
    match method {
        "unweighted" => unweighted(case),
        "brute" => brute(case),
        "ideal" => ideal(case),
        _ => Err(format!("unknown benchmark method {method}")),
    }
}

fn self_check() -> Result<(), String> {
    let small = cases(Suite::Small, None);
    let mut unit_checks = 0;
    for case in &small {
        let hstar = brute(case)?;
        if ideal(case)? != hstar {
            return Err(format!(
                "weighted ideal self-check mismatch: {} {}",
                case.name, case.weight_name
            ));
        }
        if case.weight_name == "one" {
            unit_checks += 1;
            if unweighted(case)? != hstar
                || hstar.iter().sum::<BigInt>() != case.extensions
                || BigInt::from(case.poset.linear_extensions().len()) != case.extensions
            {
                return Err(format!("constant-one self-check mismatch: {}", case.name));
            }
        }
        // At fixed x0 = k on the chain 1 < 0, x1 has k + 1 choices.
        if case.weight_name == "one-minus-2x0" && hstar != [1, -5, 0, 0].map(BigInt::from) {
            return Err("signed chain numerator mismatch".into());
        }
        if case.weight_name == "xy2" && hstar != [0, 2, 31, 63, 23, 1, 0].map(BigInt::from) {
            return Err("antichain-3 numerator mismatch".into());
        }
    }
    println!(
        "{}",
        json!({"status":"ok", "check":"self-check", "posets":unit_checks, "brute_cases":small.len(), "unweighted_comparisons":unit_checks, "ideal_comparisons":small.len()})
    );
    Ok(())
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    if args.self_check {
        return self_check();
    }
    let mut found = false;
    for case in cases(args.suite, args.case.as_deref()) {
        if args
            .weight
            .as_ref()
            .is_some_and(|name| name != case.weight_name)
        {
            continue;
        }
        if !args.list
            && args.method == "unweighted"
            && args.weight.is_none()
            && case.weight_name != "one"
        {
            continue;
        }
        found = true;
        let mut record = case.metadata();
        if !args.list {
            let start = Instant::now();
            let result = evaluate(&args.method, &case);
            record["seconds"] = json!(start.elapsed().as_secs_f64());
            record["method"] = json!(args.method);
            match result {
                Ok(hstar) => {
                    record["hstar"] =
                        json!(hstar.iter().map(ToString::to_string).collect::<Vec<_>>());
                    record["status"] = json!("complete");
                }
                Err(error) => {
                    record["status"] = json!("error");
                    record["hstar"] = Value::Null;
                    record["error"] = json!(error);
                    println!("{record}");
                    return Err(error);
                }
            }
        }
        println!("{record}");
    }
    if !found {
        return Err("no matching benchmark case".into());
    }
    Ok(())
}
