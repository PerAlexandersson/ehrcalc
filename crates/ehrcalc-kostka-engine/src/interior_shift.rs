//! Relative-interior counts of primitive straight Gelfand--Tsetlin fibres by an
//! ordinary Kostka count of a shifted shape.
//!
//! Let `w` be the decreasing rearrangement of a nonnegative content of length
//! `n`, and pad the straight shape `lambda` to length `n`. The pair is
//! *primitive* when every proper dominance deficit `C_h = sum_{i<=h} (lambda_i -
//! w_i)` is strictly positive (and the total deficit is zero). Group the indices
//! into maximal blocks `[s, e]` of equal parts of `lambda` (one-based) and put
//! `delta_i = n + 1 - s - e` on each block; the `delta_i` sum to zero. Then at
//! every dilation `t >= 1` the number of integer points in the relative
//! interior of `t GT(lambda, w)` equals the ordinary Kostka number with top row
//! `t lambda - delta` and content `t w`. It is zero when the shifted top row is
//! not weakly decreasing or does not dominate `t w`; otherwise a common
//! determinant translation (subtracting the last shifted part from every part
//! and every content entry) turns it into an ordinary partition count.
//!
//! Translating every free GT site by `n + 1 - i - j` (and every site inside an
//! equal-part block by its block's value) turns the strict interlacing
//! inequalities into weak ones with integral inverse; this is the proof in the
//! stretched-LR research notes (`interior_shift_for_straight_kostka.md`).
//! The Ehrhart polynomial of a GT fibre does not depend on the order of the
//! content (Kostka symmetry at every dilation), so by reciprocity neither does
//! the interior count; the decreasing order is used here.
//!
//! The strict DP remains the evaluator for every other input (skew shapes,
//! flags, nonprimitive pairs, translations that do not fit in `u32`).

use crate::affine_hull::{rational, AffineHull, RationalPolyhedron};
use crate::kostka_dp::{try_flagged_skew_kostka, try_skew_kostka};
use crate::Partition;
use num_bigint::BigUint;
use num_rational::BigRational;
use num_traits::{One, Zero};

/// The shift data of a primitive straight pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrimitiveInteriorShift {
    /// `lambda` padded to the content length.
    top: Vec<i64>,
    /// The content in decreasing order.
    weight: Vec<i64>,
    /// The shift `delta_i` of each top-row index.
    delta: Vec<i64>,
}

impl PrimitiveInteriorShift {
    /// The shift of `(lambda, w)` if the pair is straight and primitive.
    pub(crate) fn new(lambda: &Partition, w: &[u32]) -> Option<Self> {
        let n = w.len();
        if n < 2 || lambda.num_parts() > n {
            return None;
        }
        let top: Vec<i64> = (0..n).map(|i| i64::from(lambda.part(i))).collect();
        let mut weight: Vec<i64> = w.iter().map(|&x| i64::from(x)).collect();
        weight.sort_unstable_by(|a, b| b.cmp(a));
        let mut deficit = 0i64;
        for i in 0..n {
            deficit += top[i] - weight[i];
            if i + 1 < n && deficit <= 0 {
                return None;
            }
        }
        if deficit != 0 {
            return None;
        }
        let mut delta = vec![0i64; n];
        let mut start = 0;
        while start < n {
            let mut end = start + 1;
            while end < n && top[end] == top[start] {
                end += 1;
            }
            // One-based block [start + 1, end]: delta = n + 1 - (start + 1) - end.
            let value = n as i64 - start as i64 - end as i64;
            delta[start..end].fill(value);
            start = end;
        }
        Some(Self { top, weight, delta })
    }

    /// The number of relative-interior integer points of the dilation
    /// `t GT(lambda, w)`, or `None` when the translated count does not fit the
    /// ordinary DP (the caller then uses the strict DP).
    pub(crate) fn interior_count(
        &self,
        t: u64,
        max_states: Option<usize>,
    ) -> Option<Result<BigUint, String>> {
        let t = i64::try_from(t).ok()?;
        let shifted: Vec<i64> = self
            .top
            .iter()
            .zip(&self.delta)
            .map(|(&part, &shift)| part.checked_mul(t)?.checked_sub(shift))
            .collect::<Option<_>>()?;
        if shifted.windows(2).any(|pair| pair[0] < pair[1]) {
            return Some(Ok(BigUint::zero()));
        }
        let content: Vec<i64> = self
            .weight
            .iter()
            .map(|&entry| entry.checked_mul(t))
            .collect::<Option<_>>()?;
        let mut deficit = 0i64;
        for (&mark, &entry) in shifted.iter().zip(&content) {
            deficit += mark - entry;
            if deficit < 0 {
                return Some(Ok(BigUint::zero()));
            }
        }
        let determinant = *shifted.last()?;
        let parts = shifted
            .iter()
            .map(|&x| u32::try_from(x - determinant).ok())
            .collect::<Option<Vec<_>>>()?;
        let content = content
            .iter()
            .map(|&x| u32::try_from(x - determinant).ok())
            .collect::<Option<Vec<_>>>()?;
        Some(try_skew_kostka(
            &Partition::from_sorted(parts),
            &Partition::empty(),
            &content,
            max_states,
            true,
        ))
    }
}

/// Relative-interior counts of flagged or skew GT fibres by one weak flagged
/// skew Kostka count (stretched-LR notes, `flagged_skew_interior_shifts.md`).
///
/// Write `x_ij` for the multiplicity of letter `j` in row `i` (one-based) and
/// let the letters allowed in row `i` by the per-label row flags form an
/// interval `[a_i, b_i]` with both endpoints weakly increasing in `i`. Suppose
/// some real point at dilation one has every allowed multiplicity and every
/// adjacent-row comparison in the overlap `a_(i+1) <= j <= b_i` positive,
/// checked exactly: none of these inequalities is an implicit equality of the
/// row-multiplicity system (`affine_hull`).
///
/// - *Skew* (`lambda` and `mu` strictly decreasing over the `r` rows, the last
///   inner part may be zero): with `A_i = 2(r - i) + a_i - 1`,
///   `B_i = 2(r - i) + b_i` and `m_j = #{i : a_i <= j <= b_i}`, the interior
///   count at dilation `t >= 1` is the weak flagged count of
///   `(t lambda - B) / (t mu - A)` (after a common horizontal translation) with
///   content `t w - m`.
/// - *Straight* (`mu` empty, `lambda` strictly decreasing and positive, the
///   allowed interval of row `i` is `[i, b_i]` with `b_i >= i + 1` for `i < r`):
///   with `d_ij = r - i + 1` for `j = i`, `1` for `i < j <= b_i`, the interior
///   count is the weak flagged count of `t lambda - d` (row totals of `d`) with
///   content `t w - e` (column totals of `d`).
///
/// An invalid shifted shape or a negative content entry means zero. The flags
/// are unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FlaggedInteriorShift {
    outer: Vec<i64>,
    inner: Vec<i64>,
    outer_shift: Vec<i64>,
    inner_shift: Vec<i64>,
    weight: Vec<i64>,
    weight_shift: Vec<i64>,
    upper_flags: Option<Vec<u32>>,
    lower_flags: Option<Vec<u32>>,
}

impl FlaggedInteriorShift {
    /// The shift of a flagged or skew pair satisfying the hypotheses above.
    pub(crate) fn new(
        lambda: &Partition,
        mu: &Partition,
        w: &[u32],
        upper_flags: Option<&[u32]>,
        lower_flags: Option<&[u32]>,
    ) -> Option<Self> {
        let rows = lambda.num_parts();
        let letters = w.len();
        if rows == 0 || letters == 0 || mu.num_parts() > rows {
            return None;
        }
        if upper_flags.is_some_and(|flags| flags.len() != letters)
            || lower_flags.is_some_and(|flags| flags.len() != letters)
        {
            return None;
        }
        let outer: Vec<i64> = (0..rows).map(|i| i64::from(lambda.part(i))).collect();
        let inner: Vec<i64> = (0..rows).map(|i| i64::from(mu.part(i))).collect();
        if outer.windows(2).any(|pair| pair[0] <= pair[1]) {
            return None;
        }
        // Allowed letters of each row (one-based rows and letters).
        let allowed = |row: usize, letter: usize| -> bool {
            let lowest_row = lower_flags.map_or(1, |flags| flags[letter - 1] as usize);
            let highest_row = upper_flags.map_or(usize::MAX, |flags| flags[letter - 1] as usize);
            lowest_row <= row && row <= highest_row
        };
        let straight = mu.is_empty();
        if !straight && inner[..rows - 1].windows(2).any(|pair| pair[0] <= pair[1]) {
            return None;
        }
        if !straight && rows >= 2 && inner[rows - 2] <= inner[rows - 1] {
            return None;
        }
        let mut intervals = Vec::with_capacity(rows);
        for row in 1..=rows {
            // A straight row i holds letters >= i only.
            let first_possible = if straight { row } else { 1 };
            let letters_here: Vec<usize> = (first_possible..=letters)
                .filter(|&letter| allowed(row, letter))
                .collect();
            let (&first, &last) = (letters_here.first()?, letters_here.last()?);
            if letters_here.len() != last - first + 1 {
                return None;
            }
            intervals.push((first, last));
        }
        if intervals
            .windows(2)
            .any(|pair| pair[1].0 < pair[0].0 || pair[1].1 < pair[0].1)
        {
            return None;
        }
        if straight {
            // Row i must allow exactly [i, b_i] with b_i >= i + 1 below the last row.
            for (index, &(first, last)) in intervals.iter().enumerate() {
                let row = index + 1;
                if first != row || (row < rows && last < row + 1) {
                    return None;
                }
            }
        }

        if !strictly_feasible(&intervals, &outer, &inner, w) {
            return None;
        }

        let r = rows as i64;
        let mut outer_shift = vec![0i64; rows];
        let mut inner_shift = vec![0i64; rows];
        let mut weight_shift = vec![0i64; letters];
        for (index, &(first, last)) in intervals.iter().enumerate() {
            let i = index as i64 + 1;
            if straight {
                // d_ii = r - i + 1, d_ij = 1 for i < j <= b_i.
                let diagonal = r - i + 1;
                outer_shift[index] = diagonal + (last as i64 - i);
                weight_shift[index] += diagonal;
                for letter in (index + 2)..=last {
                    weight_shift[letter - 1] += 1;
                }
            } else {
                inner_shift[index] = 2 * (r - i) + first as i64 - 1;
                outer_shift[index] = 2 * (r - i) + last as i64;
                for letter in first..=last {
                    weight_shift[letter - 1] += 1;
                }
            }
        }
        Some(Self {
            outer,
            inner,
            outer_shift,
            inner_shift,
            weight: w.iter().map(|&x| i64::from(x)).collect(),
            weight_shift,
            upper_flags: upper_flags.map(<[u32]>::to_vec),
            lower_flags: lower_flags.map(<[u32]>::to_vec),
        })
    }

    /// The number of relative-interior integer points of the dilation `t`, or
    /// `None` when the shifted data do not fit `u32` (the caller then uses the
    /// strict DP).
    pub(crate) fn interior_count(&self, t: u64) -> Option<Result<BigUint, String>> {
        let t = i64::try_from(t).ok()?;
        let scale = |values: &[i64], shifts: &[i64]| -> Option<Vec<i64>> {
            values
                .iter()
                .zip(shifts)
                .map(|(&value, &shift)| value.checked_mul(t)?.checked_sub(shift))
                .collect()
        };
        let outer = scale(&self.outer, &self.outer_shift)?;
        let inner = scale(&self.inner, &self.inner_shift)?;
        let weight = scale(&self.weight, &self.weight_shift)?;
        if weight.iter().any(|&entry| entry < 0)
            || outer.windows(2).any(|pair| pair[0] < pair[1])
            || inner.windows(2).any(|pair| pair[0] < pair[1])
            || outer.iter().zip(&inner).any(|(&o, &i)| o < i)
        {
            return Some(Ok(BigUint::zero()));
        }
        // A common horizontal translation makes both shapes nonnegative.
        let lowest = inner
            .iter()
            .chain(&outer)
            .copied()
            .min()
            .unwrap_or(0)
            .min(0);
        let to_parts = |row: &[i64]| -> Option<Vec<u32>> {
            row.iter()
                .map(|&x| u32::try_from(x - lowest).ok())
                .collect()
        };
        let outer = Partition::from_sorted(to_parts(&outer)?);
        let inner = Partition::from_sorted(to_parts(&inner)?);
        let weight = weight
            .iter()
            .map(|&x| u32::try_from(x).ok())
            .collect::<Option<Vec<_>>>()?;
        Some(try_flagged_skew_kostka(
            &outer,
            &inner,
            &weight,
            self.upper_flags.as_deref(),
            self.lower_flags.as_deref(),
            None,
        ))
    }
}

/// Whether some real point at dilation one has every allowed multiplicity and
/// every adjacent-row comparison in the overlap `a_(i+1) <= j <= b_i` strictly
/// positive: no such inequality is an implicit equality of the row-multiplicity
/// system (exact certified affine hull).
fn strictly_feasible(
    intervals: &[(usize, usize)],
    outer: &[i64],
    inner: &[i64],
    w: &[u32],
) -> bool {
    let mut cell_index = std::collections::HashMap::new();
    for (row, &(first, last)) in intervals.iter().enumerate() {
        for letter in first..=last {
            let next = cell_index.len();
            cell_index.insert((row, letter), next);
        }
    }
    let one = || BigRational::one();
    let mut system = RationalPolyhedron::new(cell_index.len());
    for (row, &(first, last)) in intervals.iter().enumerate() {
        system.add_equality(
            (first..=last).map(|letter| (cell_index[&(row, letter)], one())),
            rational(outer[row] - inner[row]),
        );
    }
    for (index, &content) in w.iter().enumerate() {
        let letter = index + 1;
        let cells: Vec<_> = (0..intervals.len())
            .filter_map(|row| cell_index.get(&(row, letter)).map(|&cell| (cell, one())))
            .collect();
        if cells.is_empty() {
            if content != 0 {
                return false;
            }
            continue;
        }
        system.add_equality(cells, rational(content));
    }
    for &cell in cell_index.values() {
        system.add_inequality([(cell, -one())], BigRational::zero());
    }
    for row in 0..intervals.len().saturating_sub(1) {
        let (first, last) = intervals[row];
        let (next_first, next_last) = intervals[row + 1];
        for letter in next_first..=last {
            // D = (mu_i - mu_(i+1)) + sum_{h < j} x_ih - sum_{h <= j} x_(i+1)h >= 0.
            let mut coefficients = Vec::new();
            for h in first..letter.min(last + 1) {
                coefficients.push((cell_index[&(row, h)], -one()));
            }
            for h in next_first..=letter.min(next_last) {
                coefficients.push((cell_index[&(row + 1, h)], one()));
            }
            system.add_inequality(coefficients, rational(inner[row] - inner[row + 1]));
        }
    }
    match system.affine_hull() {
        AffineHull::Empty => false,
        AffineHull::Nonempty(hull) => !hull.implicit_equalities.iter().any(|&tight| tight),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kostka_dp::try_strict_skew_kostka;

    fn scaled(parts: &[u32], t: u32) -> Vec<u32> {
        parts.iter().map(|&x| x * t).collect()
    }

    /// Every composition of `total` into `length` parts with entries at most `cap`.
    fn compositions(total: u32, length: usize, cap: u32) -> Vec<Vec<u32>> {
        if length == 0 {
            return if total == 0 { vec![vec![]] } else { vec![] };
        }
        let mut out = Vec::new();
        for first in 0..=total.min(cap) {
            for mut rest in compositions(total - first, length - 1, cap) {
                rest.insert(0, first);
                out.push(rest);
            }
        }
        out
    }

    fn partitions(total: u32, length: usize, largest: u32) -> Vec<Vec<u32>> {
        if length == 0 {
            return if total == 0 { vec![vec![]] } else { vec![] };
        }
        let mut out = Vec::new();
        for first in (0..=total.min(largest)).rev() {
            for mut rest in partitions(total - first, length - 1, first) {
                rest.insert(0, first);
                out.push(rest);
            }
        }
        out
    }

    /// The shifted ordinary count equals the strict DP on every primitive
    /// straight pair with at most five rows and size at most eight, at
    /// dilations one to three, for every order of the content (including
    /// zero entries, walls where shifted marks coincide and determinant
    /// translations).
    #[test]
    fn shifted_counts_equal_the_strict_dp() {
        let mut primitive = 0;
        let mut nonzero = 0;
        for size in 2..=8u32 {
            for rows in 2..=5usize {
                for lambda in partitions(size, rows, size) {
                    let partition = Partition::from_sorted(lambda.clone());
                    for w in compositions(size, rows, size) {
                        let Some(shift) = PrimitiveInteriorShift::new(&partition, &w) else {
                            continue;
                        };
                        primitive += 1;
                        for t in 1..=3u32 {
                            let lambda_t = Partition::from_sorted(scaled(&lambda, t));
                            let w_t = scaled(&w, t);
                            let strict = try_strict_skew_kostka(
                                &lambda_t,
                                &Partition::empty(),
                                &w_t,
                                None,
                                false,
                            )
                            .unwrap();
                            let shifted = shift
                                .interior_count(u64::from(t), None)
                                .expect("small inputs translate")
                                .unwrap();
                            assert_eq!(shifted, strict, "lambda {lambda:?}, w {w:?}, t {t}");
                            if !strict.is_zero() {
                                nonzero += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(primitive > 1000 && nonzero > 1000, "{primitive} {nonzero}");
    }

    #[test]
    fn nonprimitive_skew_and_short_inputs_are_declined() {
        // A dominance deficit of zero at a proper prefix.
        let lambda = Partition::from_sorted(vec![2, 1, 1]);
        assert!(PrimitiveInteriorShift::new(&lambda, &[2, 1, 1]).is_none());
        // More rows than content entries, and a single row.
        assert!(PrimitiveInteriorShift::new(&lambda, &[4]).is_none());
        assert!(PrimitiveInteriorShift::new(&Partition::from_sorted(vec![3]), &[3]).is_none());
        // Primitive: (3, 1) over (2, 2).
        let shift = PrimitiveInteriorShift::new(&Partition::from_sorted(vec![3, 1]), &[2, 2])
            .expect("primitive");
        assert_eq!(shift.delta, vec![1, -1]);
    }

    /// Per-label row flag pairs `(lower, upper)` that are weakly increasing in
    /// the label (so every row allows an interval of letters with weakly
    /// increasing endpoints), for `letters` labels and `rows` rows.
    fn monotone_flags(letters: usize, rows: u32) -> Vec<(Vec<u32>, Vec<u32>)> {
        fn sequences(length: usize, low: u32, high: u32) -> Vec<Vec<u32>> {
            if length == 0 {
                return vec![vec![]];
            }
            let mut out = Vec::new();
            for first in low..=high {
                for mut rest in sequences(length - 1, first, high) {
                    rest.insert(0, first);
                    out.push(rest);
                }
            }
            out
        }
        let mut out = Vec::new();
        for lower in sequences(letters, 1, rows) {
            for upper in sequences(letters, 1, rows) {
                if lower.iter().zip(&upper).all(|(l, u)| l <= u) {
                    out.push((lower.clone(), upper));
                }
            }
        }
        out
    }

    /// The flagged/skew shift equals the strict flagged DP wherever its
    /// hypotheses hold: every two- and three-row shape with parts at most
    /// five (straight, and skew with strictly decreasing inner rows), every
    /// content of length three or four with entries at most three, every
    /// monotone flag pair, dilations one to three.
    #[test]
    fn flagged_shift_counts_equal_the_strict_dp() {
        use crate::kostka_dp::try_strict_flagged_skew_kostka;
        let mut applied = [0usize; 2];
        let mut nonzero = 0;
        for rows in 2..=3usize {
            for outer in (1..=15).flat_map(|n| partitions(n, rows, 5)) {
                if outer.windows(2).any(|p| p[0] <= p[1]) || outer[rows - 1] == 0 {
                    continue;
                }
                let mut inners = vec![vec![]];
                for size in 1..=8u32 {
                    for inner in partitions(size, rows, 4) {
                        let strict = inner[..rows - 1].windows(2).all(|p| p[0] > p[1])
                            && inner[rows - 2] > inner[rows - 1];
                        if strict && inner.iter().zip(&outer).all(|(i, o)| i < o) {
                            inners.push(inner);
                        }
                    }
                }
                for inner in inners {
                    let lambda = Partition::from_sorted(outer.clone());
                    let mu = Partition::from_sorted(inner.clone());
                    let size = outer.iter().sum::<u32>() - inner.iter().sum::<u32>();
                    for letters in 3..=4usize {
                        for w in compositions(size, letters, 3) {
                            for (lower, upper) in monotone_flags(letters, rows as u32) {
                                let flags_upper = Some(upper.as_slice());
                                let flags_lower = Some(lower.as_slice());
                                let Some(shift) = FlaggedInteriorShift::new(
                                    &lambda,
                                    &mu,
                                    &w,
                                    flags_upper,
                                    flags_lower,
                                ) else {
                                    continue;
                                };
                                applied[usize::from(inner.is_empty())] += 1;
                                for t in 1..=3u32 {
                                    let strict = try_strict_flagged_skew_kostka(
                                        &Partition::from_sorted(scaled(&outer, t)),
                                        &Partition::from_sorted(scaled(&inner, t)),
                                        &scaled(&w, t),
                                        flags_upper,
                                        flags_lower,
                                        None,
                                    )
                                    .unwrap();
                                    let shifted = shift
                                        .interior_count(u64::from(t))
                                        .expect("small inputs translate")
                                        .unwrap();
                                    assert_eq!(
                                        shifted, strict,
                                        "{outer:?}/{inner:?} w {w:?} lower {lower:?} upper {upper:?} t {t}"
                                    );
                                    if !strict.is_zero() {
                                        nonzero += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // [skew, straight] applications and nonzero interior counts.
        assert!(
            applied[0] > 5000 && applied[1] > 1000 && nonzero > 10_000,
            "{applied:?} {nonzero}"
        );
    }

    /// The note's examples: the skew `(8,6)/(3,0)` with content `(3,3,3,2)` and
    /// label row bounds giving rows `[1,3], [1,4]`, interior `6t^2 - 4t + 1`, and
    /// the straight `(8,6,3)` with row maxima `(3,4,5)`, interior
    /// `2, 13, 34, 65, 106, 157`.
    #[test]
    fn note_examples() {
        // Row 1 allows letters 1..3, row 2 letters 1..4: label 4 only in row 2.
        let skew = FlaggedInteriorShift::new(
            &Partition::from_sorted(vec![8, 6]),
            &Partition::from_sorted(vec![3]),
            &[3, 3, 3, 2],
            Some(&[2, 2, 2, 2]),
            Some(&[1, 1, 1, 2]),
        )
        .expect("strictly feasible");
        for t in 1..=6u64 {
            let expected = 6 * t * t - 4 * t + 1;
            assert_eq!(
                skew.interior_count(t).unwrap().unwrap(),
                BigUint::from(expected)
            );
        }
        // Row maxima (3, 4, 5): label j only in rows >= the first row allowing it.
        let straight = FlaggedInteriorShift::new(
            &Partition::from_sorted(vec![8, 6, 3]),
            &Partition::empty(),
            &[4, 5, 5, 2, 1],
            None,
            Some(&[1, 1, 1, 2, 3]),
        )
        .expect("strictly feasible");
        let expected = [2u32, 13, 34, 65, 106, 157];
        for (t, &value) in (1..=6u64).zip(&expected) {
            assert_eq!(
                straight.interior_count(t).unwrap().unwrap(),
                BigUint::from(value)
            );
        }
    }
}
