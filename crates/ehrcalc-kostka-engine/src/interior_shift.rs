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

use crate::kostka_dp::try_skew_kostka;
use crate::Partition;
use num_bigint::BigUint;
use num_traits::Zero;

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
}
