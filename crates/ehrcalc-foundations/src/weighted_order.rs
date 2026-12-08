//! Polynomially weighted Ehrhart series of order polytopes.

use super::{
    mask_contains, mask_insert, mask_is_subset, sum_frontier_assignments, FrontierStepPlan,
    IdealDpError, MaskHasher, Poset, IDEAL_DP_MAX_ELEMENTS, IDEAL_DP_U128_MAX_ELEMENTS,
};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Zero};
use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasherDefault;
use std::ops::{AddAssign, Mul, SubAssign};
use std::rc::Rc;

const MAX_WEIGHT_DEGREE: usize = 1024;
const MAX_MONOMIALS: usize = 4096;

/// Failure while constructing or evaluating a polynomial weight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeightedOrderPolytopeError {
    /// The ideal program exceeded its element or state limit.
    IdealDp(IdealDpError),
    /// A variable in the normalized weight has no corresponding poset vertex.
    VariableOutOfRange {
        /// Zero-based variable index.
        variable: usize,
        /// Number of poset elements.
        elements: usize,
    },
    /// The normalized weight contains too many distinct monomials.
    TooManyMonomials {
        /// Number of nonzero monomials after collecting like terms.
        monomials: usize,
        /// Largest supported number of monomials.
        max: usize,
    },
    /// A nonzero monomial exceeds the supported total degree.
    WeightDegreeTooLarge {
        /// Largest supported total degree.
        max: usize,
    },
}

impl From<IdealDpError> for WeightedOrderPolytopeError {
    fn from(error: IdealDpError) -> Self {
        Self::IdealDp(error)
    }
}

impl std::fmt::Display for WeightedOrderPolytopeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IdealDp(error) => error.fmt(f),
            Self::VariableOutOfRange { variable, elements } => {
                write!(
                    f,
                    "weight variable x{variable} outside vertex range 0..{elements}"
                )
            }
            Self::TooManyMonomials { monomials, max } => {
                write!(f, "weight has {monomials} monomials, maximum is {max}")
            }
            Self::WeightDegreeTooLarge { max } => write!(f, "weight degree exceeds {max}"),
        }
    }
}

impl std::error::Error for WeightedOrderPolytopeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::IdealDp(error) => Some(error),
            _ => None,
        }
    }
}

/// A signed integer times a monomial in the original zero-based vertex variables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderPolytopeMonomialWeight {
    coefficient: BigInt,
    exponents: Vec<(usize, u32)>,
}

impl OrderPolytopeMonomialWeight {
    /// Collect repeated variables and omit zero powers. A zero coefficient
    /// clears all powers. The total degree of a nonzero term is limited to 1024.
    pub fn new(
        coefficient: BigInt,
        exponents: Vec<(usize, u32)>,
    ) -> Result<Self, WeightedOrderPolytopeError> {
        let mut powers = BTreeMap::new();
        if !coefficient.is_zero() {
            let mut degree = 0;
            for (variable, power) in exponents {
                if power == 0 {
                    continue;
                }
                if power > MAX_WEIGHT_DEGREE as u32 - degree {
                    return Err(WeightedOrderPolytopeError::WeightDegreeTooLarge {
                        max: MAX_WEIGHT_DEGREE,
                    });
                }
                degree += power;
                *powers.entry(variable).or_insert(0) += power;
            }
        }
        Ok(Self {
            coefficient,
            exponents: powers.into_iter().collect(),
        })
    }

    /// The signed integer coefficient.
    pub fn coefficient(&self) -> &BigInt {
        &self.coefficient
    }

    /// Positive powers in ascending order of original vertex label.
    pub fn exponents(&self) -> &[(usize, u32)] {
        &self.exponents
    }

    /// Sum of the exponents.
    pub fn degree(&self) -> usize {
        self.exponents
            .iter()
            .map(|&(_, power)| power as usize)
            .sum()
    }
}

/// A sparse polynomial in the original zero-based vertex variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrderPolytopePolynomialWeight {
    monomials: Vec<OrderPolytopeMonomialWeight>,
}

impl OrderPolytopePolynomialWeight {
    /// Collect like monomials, discard zero terms, and check the limit of
    /// 4096 surviving terms. An empty list represents the zero polynomial.
    pub fn new(
        monomials: Vec<OrderPolytopeMonomialWeight>,
    ) -> Result<Self, WeightedOrderPolytopeError> {
        let mut terms = BTreeMap::new();
        for term in monomials {
            *terms.entry(term.exponents).or_insert_with(BigInt::zero) += term.coefficient;
        }
        let monomials: Vec<_> = terms
            .into_iter()
            .filter(|(_, c)| !c.is_zero())
            .map(|(exponents, coefficient)| OrderPolytopeMonomialWeight {
                coefficient,
                exponents,
            })
            .collect();
        if monomials.len() > MAX_MONOMIALS {
            return Err(WeightedOrderPolytopeError::TooManyMonomials {
                monomials: monomials.len(),
                max: MAX_MONOMIALS,
            });
        }
        Ok(Self { monomials })
    }

    /// Nonzero terms in lexicographic order of their sparse exponent lists.
    pub fn monomials(&self) -> &[OrderPolytopeMonomialWeight] {
        &self.monomials
    }

    /// Maximum total degree among the surviving terms, or zero for the zero weight.
    pub fn degree(&self) -> usize {
        self.monomials
            .iter()
            .map(OrderPolytopeMonomialWeight::degree)
            .max()
            .unwrap_or(0)
    }
}

/// Weighted series with denominator `(1-z)^(declared_degree+1)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeightedOrderPolytopeSeries {
    /// Number of elements, the dimension of the order polytope.
    pub elements: usize,
    /// Maximum total degree of the normalized weight (zero for the zero weight).
    pub weight_degree: usize,
    /// Sum of the number of elements and the weight degree.
    pub declared_degree: usize,
    /// Signed numerator coefficients in ascending order, padded to `declared_degree + 1`.
    pub hstar: Vec<BigInt>,
    /// Integral of the full weight over the undilated order polytope.
    pub weight_integral: BigRational,
}

impl Poset {
    /// Compute the Ehrhart series counting lattice points in each dilation of the
    /// order polytope with a polynomial weight evaluated at the lattice point.
    /// Variable `x_i` names vertex `i` of the input poset.
    ///
    /// The ideal DP charges one state for each stored nonempty (ideal, last
    /// vertex, monomial class) over all layers, where monomials with equal
    /// exponents on the ideal's vertices form one class. `None` removes this budget.
    /// At most 1024 elements are supported. A zero weight gives a zero integral
    /// and `n+1` zero coefficients. On the empty poset, a constant weight `c`
    /// gives numerator `[c]` and integral `c`, using zero states.
    ///
    /// ```
    /// use ehrcalc_foundations::poset::{
    ///     OrderPolytopeMonomialWeight, OrderPolytopePolynomialWeight, Poset,
    /// };
    /// use num_rational::BigRational;
    ///
    /// let x = OrderPolytopeMonomialWeight::new(1.into(), vec![(0, 1)])?;
    /// let weight = OrderPolytopePolynomialWeight::new(vec![x])?;
    /// let series = Poset::chain(1).weighted_order_polytope_hstar_ideal_dp(&weight, None)?;
    /// assert_eq!(series.hstar, vec![0.into(), 1.into(), 0.into()]);
    /// assert_eq!(series.weight_integral, BigRational::new(1.into(), 2.into()));
    /// # Ok::<(), ehrcalc_foundations::poset::WeightedOrderPolytopeError>(())
    /// ```
    pub fn weighted_order_polytope_hstar_ideal_dp(
        &self,
        weight: &OrderPolytopePolynomialWeight,
        max_states: Option<usize>,
    ) -> Result<WeightedOrderPolytopeSeries, WeightedOrderPolytopeError> {
        self.weighted_order_polytope_series_with(weight, |natural, powers, declared_degree| {
            let limit = max_states.unwrap_or(usize::MAX);
            match natural.n.div_ceil(64) {
                1 => natural.weighted_ideal_dp_dispatch::<1>(powers, declared_degree, limit),
                2 => natural.weighted_ideal_dp_dispatch::<2>(powers, declared_degree, limit),
                3..=4 => natural.weighted_ideal_dp_dispatch::<4>(powers, declared_degree, limit),
                5..=8 => natural.weighted_ideal_dp_dispatch::<8>(powers, declared_degree, limit),
                _ => natural.weighted_ideal_dp_dispatch::<16>(powers, declared_degree, limit),
            }
        })
    }

    /// Compute the polynomially weighted Ehrhart series by frontier counting
    /// and exact interpolation. Variables refer to the original vertex labels.
    ///
    /// For each monomial of degree `s`, sample closed and strict maps at
    /// `n+s+1` dilations in total, using weighted reciprocity for negative
    /// dilations. The plan is shared across terms and samples. The result and
    /// input limits agree with [`Self::weighted_order_polytope_hstar_ideal_dp`].
    pub fn weighted_order_polytope_hstar_frontier(
        &self,
        weight: &OrderPolytopePolynomialWeight,
    ) -> Result<WeightedOrderPolytopeSeries, WeightedOrderPolytopeError> {
        self.weighted_order_polytope_series_with(weight, |natural, powers, _| {
            let plans = natural.frontier_step_plans();
            Ok(weight
                .monomials
                .iter()
                .enumerate()
                .map(|(slot, term)| {
                    let exponents: Vec<_> = powers.iter().map(|row| row[slot]).collect();
                    frontier_monomial_numerator(&plans, &exponents, natural.n + term.degree())
                })
                .collect())
        })
    }

    fn weighted_order_polytope_series_with(
        &self,
        weight: &OrderPolytopePolynomialWeight,
        compute: impl FnOnce(&Poset, &[Vec<u32>], usize) -> Result<Vec<Vec<BigInt>>, IdealDpError>,
    ) -> Result<WeightedOrderPolytopeSeries, WeightedOrderPolytopeError> {
        if self.n > IDEAL_DP_MAX_ELEMENTS {
            return Err(IdealDpError::TooManyElements {
                elements: self.n,
                max: IDEAL_DP_MAX_ELEMENTS,
            }
            .into());
        }
        let weight_degree = weight.degree();
        let declared_degree = self.n + weight_degree;
        let mut series = WeightedOrderPolytopeSeries {
            elements: self.n,
            weight_degree,
            declared_degree,
            hstar: vec![BigInt::zero(); declared_degree + 1],
            weight_integral: BigRational::zero(),
        };
        if weight.monomials.is_empty() {
            return Ok(series);
        }
        let (natural, permutation) = self.natural_relabeling_with_permutation();
        // One contiguous list of monomial powers for each appendable vertex.
        let mut powers = vec![vec![0; weight.monomials.len()]; self.n];
        for (slot, term) in weight.monomials.iter().enumerate() {
            for &(variable, power) in &term.exponents {
                let &y = permutation.get(variable).ok_or(
                    WeightedOrderPolytopeError::VariableOutOfRange {
                        variable,
                        elements: self.n,
                    },
                )?;
                powers[y][slot] = power;
            }
        }
        if self.n == 0 {
            let constant = weight.monomials[0].coefficient.clone();
            series.hstar[0] = constant.clone();
            series.weight_integral = BigRational::from_integer(constant);
            return Ok(series);
        }

        let numerators = compute(&natural, &powers, declared_degree)?;
        combine_numerators(&mut series, weight, numerators);
        Ok(series)
    }

    fn weighted_ideal_dp_dispatch<const W: usize>(
        &self,
        powers: &[Vec<u32>],
        declared_degree: usize,
        limit: usize,
    ) -> Result<Vec<Vec<BigInt>>, IdealDpError> {
        if declared_degree <= IDEAL_DP_U128_MAX_ELEMENTS {
            weighted_ideal_dp::<W, u128>(&self.parents, powers, limit)
        } else {
            weighted_ideal_dp::<W, BigInt>(&self.parents, powers, limit)
        }
    }
}

// Interpolate directly in the basis binom(m+d-j, d), whose coefficients
// are the numerator h_j. Closed counts at m=0,1,... give its low end.
// Since (-1)^d binom(-m+d-j, d) = binom(m+j-1, d), strict counts at
// m=1,2,... give the same expansion with h_d,...,h_0 in reverse order.
fn frontier_monomial_numerator(
    plans: &[FrontierStepPlan],
    exponents: &[u32],
    degree: usize,
) -> Vec<BigInt> {
    let count = |first, last, strict| {
        sum_frontier_assignments(plans, first, last, strict, exponents.iter().copied())
    };
    let mut low: Vec<_> = (0..=degree / 2).map(|m| count(0, m, false)).collect();
    let mut high: Vec<_> = (1..=degree.div_ceil(2))
        .map(|m| count(1, m - 1, true))
        .collect();

    // Multiply both truncated sample series by (1-z)^(d+1). The strict
    // series starts with the count at m=1, so index zero gives h_d.
    for samples in [&mut low, &mut high] {
        for _ in 0..=degree {
            for i in (1..samples.len()).rev() {
                let (lower, upper) = samples.split_at_mut(i);
                upper[0] -= &lower[i - 1];
            }
        }
    }
    low.extend(high.into_iter().rev());
    low
}

// Combine terms of equal degree first. Each step to the next denominator
// multiplies the accumulated numerator by (1-z). Integrate each homogeneous
// component using its own factorial before raising its denominator.
fn combine_numerators(
    series: &mut WeightedOrderPolytopeSeries,
    weight: &OrderPolytopePolynomialWeight,
    numerators: Vec<Vec<BigInt>>,
) {
    let n = series.elements;
    let mut homogeneous = BTreeMap::new();
    for (term, numerator) in weight.monomials.iter().zip(numerators) {
        let sum = homogeneous
            .entry(term.degree())
            .or_insert_with(|| vec![BigInt::zero(); numerator.len()]);
        for (coefficient, value) in sum.iter_mut().zip(numerator) {
            *coefficient += &term.coefficient * value;
        }
    }
    let first_degree = *homogeneous.first_key_value().expect("nonzero weight").0;
    let mut factorial: BigInt = (1..=n + first_degree).map(BigInt::from).product();
    for degree in first_degree..=series.weight_degree {
        if degree > first_degree {
            factorial *= n + degree;
            for q in (1..=n + degree).rev() {
                let (lower, upper) = series.hstar.split_at_mut(q);
                upper[0] -= &lower[q - 1];
            }
        }
        if let Some(sum) = homogeneous.remove(&degree) {
            series.weight_integral += BigRational::new(sum.iter().sum(), factorial.clone());
            for (coefficient, value) in series.hstar.iter_mut().zip(sum) {
                *coefficient += value;
            }
        }
    }
}

// Applying z*d/dz to N/(1-z)^D raises the denominator power to D+1.
// Each slot stores exactly D coefficients, including high zeros, so this
// length gives D without storing degrees in the ideal key.
fn apply_euler_powers<C>(numerator: &mut Vec<C>, power: u32)
where
    C: Clone + Zero + From<u32> + Mul<Output = C>,
{
    numerator.reserve(power as usize);
    for _ in 0..power {
        let denominator = numerator.len();
        numerator.push(C::zero());
        for q in (1..=denominator).rev() {
            numerator[q] = numerator[q].clone() * C::from(q as u32)
                + numerator[q - 1].clone() * C::from((denominator + 1 - q) as u32);
        }
        numerator[0] = C::zero();
    }
}

struct WeightedRow<C> {
    last: usize,
    /// One numerator per monomial class of the row's ideal.
    numerators: Vec<Vec<C>>,
}

type WeightedLayer<const W: usize, C> =
    HashMap<[u64; W], Vec<WeightedRow<C>>, BuildHasherDefault<MaskHasher>>;

/// Monomials with equal exponents on every weighted vertex of an ideal have
/// equal numerators there, so the DP stores one numerator per class. Classes
/// only split as weighted vertices are appended.
struct MonomialClasses {
    /// Class of each monomial slot.
    class_of_slot: Vec<usize>,
    /// Smallest slot of each class.
    representatives: Vec<usize>,
}

impl MonomialClasses {
    fn new<const W: usize>(powers: &[Vec<u32>], placed: &[u64; W]) -> Self {
        let weighted: Vec<_> = (0..powers.len())
            .filter(|&v| mask_contains(placed, v))
            .collect();
        let mut classes = HashMap::new();
        let mut representatives = Vec::new();
        let class_of_slot = (0..powers[0].len())
            .map(|slot| {
                let restriction: Vec<_> = weighted.iter().map(|&v| powers[v][slot]).collect();
                *classes.entry(restriction).or_insert_with(|| {
                    representatives.push(slot);
                    representatives.len() - 1
                })
            })
            .collect();
        Self {
            class_of_slot,
            representatives,
        }
    }
}

/// Class partitions keyed by the weighted vertices an ideal contains.
struct MonomialClassCache<'a, const W: usize> {
    powers: &'a [Vec<u32>],
    weighted: [u64; W],
    cache: HashMap<[u64; W], Rc<MonomialClasses>, BuildHasherDefault<MaskHasher>>,
}

impl<'a, const W: usize> MonomialClassCache<'a, W> {
    fn new(powers: &'a [Vec<u32>]) -> Self {
        let mut weighted = [0; W];
        for (v, row) in powers.iter().enumerate() {
            if row.iter().any(|&power| power > 0) {
                mask_insert(&mut weighted, v);
            }
        }
        Self {
            powers,
            weighted,
            cache: HashMap::default(),
        }
    }

    fn classes(&mut self, ideal: &[u64; W]) -> Rc<MonomialClasses> {
        let mut placed = *ideal;
        for (word, weighted) in placed.iter_mut().zip(&self.weighted) {
            *word &= weighted;
        }
        let powers = self.powers;
        Rc::clone(
            self.cache
                .entry(placed)
                .or_insert_with(|| Rc::new(MonomialClasses::new(powers, &placed))),
        )
    }
}

fn add_slots<C: for<'a> AddAssign<&'a C>>(sums: &mut [Vec<C>], slots: &[Vec<C>]) {
    for (sum, slot) in sums.iter_mut().zip(slots) {
        for (entry, value) in sum.iter_mut().zip(slot) {
            *entry += value;
        }
    }
}

fn weighted_ideal_dp<const W: usize, C>(
    parents: &[Vec<usize>],
    powers: &[Vec<u32>],
    limit: usize,
) -> Result<Vec<Vec<BigInt>>, IdealDpError>
where
    C: Clone
        + Zero
        + One
        + From<u32>
        + Into<BigInt>
        + Mul<Output = C>
        + for<'a> AddAssign<&'a C>
        + for<'a> SubAssign<&'a C>,
{
    let n = parents.len();
    let mut remaining = limit;
    let mut charge_row = |classes: usize| {
        remaining = remaining
            .checked_sub(classes)
            .ok_or(IdealDpError::StateLimitExceeded { max_states: limit })?;
        Ok::<(), IdealDpError>(())
    };
    let mut class_cache = MonomialClassCache::<W>::new(powers);

    let mut below = vec![[0u64; W]; n];
    let mut layer = WeightedLayer::<W, C>::default();
    for (y, lower) in parents.iter().enumerate() {
        for &parent in lower {
            mask_insert(&mut below[y], parent);
        }
        if lower.is_empty() {
            let mut mask = [0; W];
            mask_insert(&mut mask, y);
            let classes = class_cache.classes(&mask);
            charge_row(classes.representatives.len())?;
            let numerators = classes
                .representatives
                .iter()
                .map(|&slot| {
                    let mut numerator = vec![C::one()];
                    apply_euler_powers(&mut numerator, powers[y][slot]);
                    numerator
                })
                .collect();
            layer.insert(
                mask,
                vec![WeightedRow {
                    last: y,
                    numerators,
                }],
            );
        }
    }

    for _ in 1..n {
        let mut next = WeightedLayer::default();
        for (mask, mut rows) in layer {
            rows.sort_unstable_by_key(|row| row.last);
            let mut total = rows[0].numerators.clone();
            for row in &rows[1..] {
                add_slots(&mut total, &row.numerators);
            }
            let mut lower: Vec<_> = total.iter().map(|p| vec![C::zero(); p.len()]).collect();
            let mut consumed = 0;
            let parent_classes = class_cache.classes(&mask);
            for (y, below_y) in below.iter().enumerate() {
                if mask_contains(&mask, y) || !mask_is_subset(below_y, &mask) {
                    continue;
                }
                let mut target = mask;
                mask_insert(&mut target, y);
                let classes = class_cache.classes(&target);
                charge_row(classes.representatives.len())?;
                while consumed < rows.len() && rows[consumed].last < y {
                    add_slots(&mut lower, &rows[consumed].numerators);
                    consumed += 1;
                }
                // The lower prefix keeps its degree. Every other row gains a descent.
                let shifted: Vec<_> = lower
                    .iter()
                    .zip(&total)
                    .map(|(prefix, all)| {
                        let mut numerator = Vec::with_capacity(prefix.len() + 1);
                        numerator.extend_from_slice(prefix);
                        numerator.push(C::zero());
                        for ((shifted, sum), low) in numerator[1..].iter_mut().zip(all).zip(prefix)
                        {
                            let mut descents = sum.clone();
                            descents -= low;
                            *shifted += &descents;
                        }
                        numerator
                    })
                    .collect();
                // Appending y refines the classes; each new class has one power of y.
                let numerators = if Rc::ptr_eq(&classes, &parent_classes) {
                    shifted
                } else {
                    classes
                        .representatives
                        .iter()
                        .map(|&slot| {
                            let mut numerator = shifted[parent_classes.class_of_slot[slot]].clone();
                            apply_euler_powers(&mut numerator, powers[y][slot]);
                            numerator
                        })
                        .collect()
                };
                next.entry(target).or_default().push(WeightedRow {
                    last: y,
                    numerators,
                });
            }
        }
        layer = next;
    }

    let mut final_mask = None;
    let mut rows = layer.into_iter().flat_map(|(mask, rows)| {
        final_mask = Some(mask);
        rows
    });
    let mut sums = rows
        .next()
        .expect("nonempty poset has a linear extension")
        .numerators;
    for row in rows {
        add_slots(&mut sums, &row.numerators);
    }
    let classes = class_cache.classes(&final_mask.expect("nonempty final layer"));
    let sums: Vec<Vec<BigInt>> = sums
        .into_iter()
        .map(|p| p.into_iter().map(Into::into).collect())
        .collect();
    Ok(classes
        .class_of_slot
        .iter()
        .map(|&class| sums[class].clone())
        .collect())
}

#[cfg(test)]
#[path = "weighted_order_tests.rs"]
mod tests;
