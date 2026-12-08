use super::*;
use crate::partition::Partition;
use crate::poset::binomial_big;
use num_traits::ToPrimitive;

fn term(coefficient: i32, exponents: &[(usize, u32)]) -> OrderPolytopeMonomialWeight {
    OrderPolytopeMonomialWeight::new(coefficient.into(), exponents.to_vec()).unwrap()
}

fn weight(terms: Vec<OrderPolytopeMonomialWeight>) -> OrderPolytopePolynomialWeight {
    OrderPolytopePolynomialWeight::new(terms).unwrap()
}

fn series(poset: &Poset, weight: &OrderPolytopePolynomialWeight) -> WeightedOrderPolytopeSeries {
    poset
        .weighted_order_polytope_hstar_ideal_dp(weight, None)
        .unwrap()
}

#[test]
fn weighted_relabeling_permutation_maps_original_vertices() {
    let p = Poset::new(4, &[(2, 0), (0, 3), (3, 1)]);
    let (natural, permutation) = p.natural_relabeling_with_permutation();
    assert_eq!(permutation, [1, 3, 0, 2]);
    assert_eq!(natural, Poset::chain(4));
    assert_eq!(natural, p.natural_relabeling());
    assert_eq!(
        natural.natural_relabeling_with_permutation().1,
        [0, 1, 2, 3]
    );
}

#[test]
fn weighted_antichain_reference() {
    let w = weight(vec![term(1, &[(0, 1), (1, 2)])]);
    let result = series(&Poset::antichain(3), &w);
    assert_eq!(result.hstar, [0, 2, 31, 63, 23, 1, 0].map(BigInt::from));
    assert_eq!(result.weight_integral, BigRational::new(1.into(), 6.into()));
    assert_eq!(
        (
            result.elements,
            result.weight_degree,
            result.declared_degree
        ),
        (3, 3, 6)
    );
}

#[test]
fn weighted_normalization_limits_and_empty_inputs() {
    let w = weight(vec![
        term(-2, &[(1, 1), (0, 2), (1, 2), (9, 0)]),
        term(1, &[(1, 3), (0, 2)]),
        term(3, &[(6, 2)]),
        term(-3, &[(6, 2)]),
        term(0, &[(8, u32::MAX)]),
    ]);
    assert_eq!(w.monomials(), &[term(-1, &[(0, 2), (1, 3)])]);
    assert_eq!(w.monomials()[0].exponents(), &[(0, 2), (1, 3)]);
    assert_eq!(w.monomials()[0].coefficient(), &(-1).into());
    assert_eq!(w.degree(), 5);
    assert_eq!(
        Poset::chain(1).weighted_order_polytope_hstar_ideal_dp(&w, None),
        Err(WeightedOrderPolytopeError::VariableOutOfRange {
            variable: 1,
            elements: 1
        })
    );
    assert!(matches!(
        OrderPolytopeMonomialWeight::new(1.into(), vec![(0, 1024), (0, u32::MAX)]),
        Err(WeightedOrderPolytopeError::WeightDegreeTooLarge { .. })
    ));
    assert!(OrderPolytopeMonomialWeight::new(1.into(), vec![(0, 1024)]).is_ok());
    let many: Vec<_> = (0..=MAX_MONOMIALS).map(|i| term(1, &[(i, 1)])).collect();
    assert!(matches!(
        OrderPolytopePolynomialWeight::new(many),
        Err(WeightedOrderPolytopeError::TooManyMonomials {
            monomials: 4097,
            ..
        })
    ));
    let zero = weight(vec![term(2, &[(0, 1)]), term(-2, &[(0, 1)])]);
    for n in [0, 3] {
        let p = Poset::chain(n);
        let s = p
            .weighted_order_polytope_hstar_ideal_dp(&zero, Some(0))
            .unwrap();
        assert_eq!(p.weighted_order_polytope_hstar_frontier(&zero).unwrap(), s);
        assert_eq!(s.weight_degree, 0);
        assert_eq!(s.hstar, vec![BigInt::zero(); n + 1]);
        assert!(s.weight_integral.is_zero());
    }
    let constant = weight(vec![term(-7, &[])]);
    let empty = Poset::chain(0)
        .weighted_order_polytope_hstar_ideal_dp(&constant, Some(0))
        .unwrap();
    assert_eq!(
        Poset::chain(0)
            .weighted_order_polytope_hstar_frontier(&constant)
            .unwrap(),
        empty
    );
    assert_eq!(empty.hstar, [BigInt::from(-7)]);
    assert_eq!(
        empty.weight_integral,
        BigRational::from_integer((-7).into())
    );
    assert!(matches!(
        Poset::chain(0).weighted_order_polytope_hstar_ideal_dp(&w, None),
        Err(WeightedOrderPolytopeError::VariableOutOfRange { .. })
    ));
    assert!(matches!(
        Poset::chain(1025).weighted_order_polytope_hstar_ideal_dp(&zero, None),
        Err(WeightedOrderPolytopeError::IdealDp(
            IdealDpError::TooManyElements { .. }
        ))
    ));
}

#[test]
fn weighted_constant_reproduces_ordinary_and_budget_counts_classes() {
    let one = weight(vec![term(1, &[])]);
    for p in [
        Poset::chain(0),
        Poset::antichain(5),
        Poset::fence(7),
        Poset::chain(129),
    ] {
        let mut expected = p.p_eulerian_polynomial_ideal_dp(None).unwrap();
        expected.resize(p.num_elements() + 1, BigInt::zero());
        assert_eq!(series(&p, &one).hstar, expected);
    }
    // A chain has one row at each size. The two monomials share one class until
    // the weighted top element is appended, so they cost 1 + 1 + 2 states.
    let p = Poset::chain(3);
    let w = weight(vec![term(1, &[]), term(2, &[(2, 1)])]);
    assert_eq!(
        p.weighted_order_polytope_hstar_ideal_dp(&w, Some(3)),
        Err(WeightedOrderPolytopeError::IdealDp(
            IdealDpError::StateLimitExceeded { max_states: 3 }
        ))
    );
    assert_eq!(
        p.weighted_order_polytope_hstar_ideal_dp(&w, Some(4))
            .unwrap(),
        series(&p, &w)
    );
}

#[test]
fn weighted_integrals_for_cubes_chains_and_mixed_degrees() {
    for exponents in [[0, 2, 3, 1], [1, 1, 0, 2], [0, 0, 0, 0]] {
        let sparse: Vec<_> = exponents.into_iter().enumerate().collect();
        let denominator = exponents.into_iter().map(|e| e + 1).product::<u32>();
        let w = weight(vec![term(-3, &sparse)]);
        assert_eq!(
            series(&Poset::antichain(4), &w).weight_integral,
            BigRational::new((-3).into(), denominator.into())
        );
    }
    let n = 5u32;
    let chain = Poset::chain(n as usize).dual();
    for i in 1..=n {
        for e in 0..=3 {
            let w = weight(vec![term(1, &[((n - i) as usize, e)])]);
            let expected = BigRational::new(
                (0..e).map(|j| i + j).product::<u32>().into(),
                ((1..=n).product::<u32>() * (0..e).map(|j| n + 1 + j).product::<u32>()).into(),
            );
            assert_eq!(series(&chain, &w).weight_integral, expected);
        }
    }
    // 1 - 4x on [0,1] has integral -1 and weighted count (m+1)(1-2m).
    let mixed = series(
        &Poset::chain(1),
        &weight(vec![term(1, &[]), term(-4, &[(0, 1)])]),
    );
    assert_eq!(
        mixed.weight_integral,
        BigRational::from_integer((-1).into())
    );
    assert_eq!(mixed.hstar, [1, -5, 0].map(BigInt::from));
}

#[test]
fn weighted_coefficient_dispatch_boundary() {
    // At degrees 34 and 35 the chain with weight x_last has numerator n*z.
    for n in [33, 34] {
        let chain = Poset::chain(n);
        let w = weight(vec![term(1, &[(n - 1, 1)])]);
        let mut expected = vec![BigInt::zero(); n + 2];
        expected[1] = n.into();
        assert_eq!(series(&chain, &w).hstar, expected);
        let mut powers = vec![vec![0]; n];
        powers[n - 1][0] = 1;
        assert_eq!(
            weighted_ideal_dp::<1, u128>(&chain.parents, &powers, n),
            weighted_ideal_dp::<1, BigInt>(&chain.parents, &powers, n)
        );
    }
    // Exercise coefficients beyond native arithmetic, with an independent integral.
    let w = weight(vec![term(1, &[(0, 40)])]);
    let large = series(&Poset::chain(1), &w);
    assert_eq!(
        Poset::chain(1)
            .weighted_order_polytope_hstar_frontier(&w)
            .unwrap(),
        large
    );
    assert!(large.hstar.iter().max().unwrap() > &BigInt::from(u128::MAX));
    assert_eq!(large.weight_integral, BigRational::new(1.into(), 41.into()));
}

// Independent oracle: enumerate tuples in the original labels, test the cover
// inequalities, then multiply the sampled series by (1-z)^(n+s+1).
fn brute_numerator(p: &Poset, w: &OrderPolytopePolynomialWeight) -> Vec<BigInt> {
    let n = p.num_elements();
    let degree = n + w.degree();
    let samples: Vec<_> = (0..=degree as i64)
        .map(|m| brute_weighted_sum(p, w, 0, m, false))
        .collect();
    (0..=degree)
        .map(|q| {
            (0..=q)
                .map(|j| {
                    let contribution = binomial_big(degree + 1, j) * samples[q - j];
                    if j % 2 == 0 {
                        contribution
                    } else {
                        -contribution
                    }
                })
                .sum()
        })
        .collect()
}

fn brute_weighted_sum(
    p: &Poset,
    w: &OrderPolytopePolynomialWeight,
    first: i64,
    last: i64,
    strict: bool,
) -> i64 {
    let width = last - first + 1;
    let mut point = vec![0i64; p.num_elements()];
    let mut sum = 0;
    for mut code in 0..width.pow(p.num_elements() as u32) {
        for x in &mut point {
            *x = first + code % width;
            code /= width;
        }
        if p.covers().iter().all(|&(i, j)| {
            if strict {
                point[i] < point[j]
            } else {
                point[i] <= point[j]
            }
        }) {
            for term in w.monomials() {
                let powers: i64 = term
                    .exponents()
                    .iter()
                    .map(|&(i, e)| point[i].pow(e))
                    .product();
                sum += term.coefficient().to_i64().unwrap() * powers;
            }
        }
    }
    sum
}

#[test]
fn weighted_seeded_posets_match_lattice_point_sums() {
    let mut seed = 0x9ea5_17e3u64;
    let mut draw = |bound: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 32) as usize) % bound
    };
    for trial in 0..30 {
        let n = 1 + trial % 5;
        let mut labels: Vec<_> = (0..n).collect();
        for i in (1..n).rev() {
            labels.swap(i, draw(i + 1));
        }
        let mut covers = vec![];
        for i in 0..n {
            for j in i + 1..n {
                if draw(3) == 0 {
                    covers.push((labels[i], labels[j]));
                }
            }
        }
        let p = Poset::new(n, &covers);
        let w = weight(vec![
            term(2, &[(draw(n), draw(4) as u32), (draw(n), 1)]),
            term(-3, &[(draw(n), draw(4) as u32)]),
            term(1, &[]),
        ]);
        let ideal = series(&p, &w);
        assert_eq!(
            p.weighted_order_polytope_hstar_frontier(&w).unwrap(),
            ideal,
            "trial {trial}"
        );
        assert_eq!(
            ideal.hstar,
            brute_numerator(&p, &w),
            "trial {trial}: {covers:?} {w:?}"
        );
    }
}

#[test]
fn weighted_frontier_matches_ideals_on_wide_posets() {
    let covers: Vec<_> = (4..8).flat_map(|i| (0..4).map(move |j| (i, j))).collect();
    let w = weight(vec![
        term(2, &[(7, 2), (0, 1)]),
        term(-5, &[(1, 3)]),
        term(3, &[]),
    ]);
    for p in [Poset::antichain(8), Poset::new(8, &covers)] {
        assert_eq!(
            p.weighted_order_polytope_hstar_frontier(&w).unwrap(),
            series(&p, &w)
        );
    }
}

#[test]
fn weighted_frontier_reciprocity_matches_strict_lattice_points() {
    for p in [Poset::antichain(2), Poset::new(3, &[(2, 0), (2, 1)])] {
        for exponent in [1, 2] {
            let w = weight(vec![term(-3, &[(0, exponent)])]);
            let result = p.weighted_order_polytope_hstar_frontier(&w).unwrap();
            let d = result.declared_degree as i64;
            let factorial: i64 = (1..=d).product();
            for m in 1..=4 {
                // Evaluate the recovered polynomial at -m via generalized binomials.
                let at_negative: BigInt = result
                    .hstar
                    .iter()
                    .enumerate()
                    .map(|(j, coefficient)| {
                        let falling: i64 = (1..=d).map(|i| i - m - j as i64).product();
                        coefficient * (falling / factorial)
                    })
                    .sum();
                let strict = brute_weighted_sum(&p, &w, 1, m - 1, true);
                assert_eq!(
                    at_negative,
                    BigInt::from((-1i64).pow(d as u32) * strict),
                    "m={m}, p={p:?}, w={w:?}"
                );
            }
        }
    }
}

#[test]
#[ignore = "release comparison of the weighted frontier and ideal routes"]
fn weighted_frontier_timing() {
    let w = weight(vec![term(1, &[(0, 2), (1, 1), (2, 1)])]);
    for (name, p) in [
        ("antichain-12", Poset::antichain(12)),
        (
            "5x6 rectangle",
            Poset::from_shape(&Partition::new(vec![6; 5])),
        ),
    ] {
        let start = std::time::Instant::now();
        let ideal = series(&p, &w);
        let ideal_time = start.elapsed();
        let start = std::time::Instant::now();
        let frontier = p.weighted_order_polytope_hstar_frontier(&w).unwrap();
        let frontier_time = start.elapsed();
        assert_eq!(frontier, ideal);
        eprintln!("{name}: frontier {frontier_time:?}, ideal {ideal_time:?}");
    }
}

#[test]
#[ignore = "release timing of a degree-four monomial"]
fn weighted_order_timing() {
    let w = weight(vec![term(1, &[(0, 2), (1, 1), (2, 1)])]);
    for (name, p) in [
        (
            "5x6 rectangle",
            Poset::from_shape(&Partition::new(vec![6; 5])),
        ),
        ("fence-20", Poset::fence(20)),
    ] {
        let start = std::time::Instant::now();
        let result = series(&p, &w);
        let elapsed = start.elapsed();
        assert!(result.weight_integral > BigRational::zero());
        eprintln!("{name}: {elapsed:?}");
    }
}
