//! Partially ordered sets (posets) on vertex set {0, 1, ..., n-1}.
//!
//! A [`Poset`] is stored as a Hasse diagram (cover relations). It supports
//! enumeration of linear extensions, order ideals, rowmotion, chain
//! polynomials, order-preserving maps (backtracking and frontier DP), order
//! polytope Ehrhart polynomials and h*-vectors, and P-Eulerian polynomials.
//!
//! # Order-preserving map counting
//!
//! Two algorithms are provided:
//! - **Backtracking** (`count_weak_order_preserving`): O(k^n), simple, good for n ≤ 8
//! - **Frontier DP** (`count_weak_order_preserving_dp`): O(n·k^w) where w is the max
//!   frontier width (number of live vertices with unprocessed children). Gives
//!   100–18000x speedup for chains, antichains, fences, and other narrow posets.
//!
//! Both auto-relabel to natural labeling if needed.
//!
//! # Ehrhart theory
//!
//! `order_polytope_ehrhart()` computes the Ehrhart polynomial of the order polytope
//! O(P) using the frontier DP and Stanley reciprocity (strict maps give negative
//! evaluation points for free). Uses `BigRational` for exact arithmetic — no overflow.
//!
//! `p_eulerian_polynomial_ideal_dp()` computes the same h*-vector directly by
//! Stanley's theorem with a dynamic program over order ideals. It is fast when
//! the poset has moderately many order ideals (long narrow posets) and takes a
//! state budget so that wide posets fail fast instead of exhausting memory.
//!
//! `order_polytope_hstar()` returns the h*-vector. By Stanley's theorem, for
//! naturally labeled posets this equals the P-Eulerian polynomial.
//!
//! # Examples
//!
//! ```
//! use ehrcalc_foundations::poset::Poset;
//!
//! // Diamond poset: 0 < 1, 0 < 2, 1 < 3, 2 < 3
//! let diamond = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
//! assert_eq!(diamond.num_linear_extensions(), 2);
//! assert_eq!(diamond.chain_polynomial(), vec![1, 4, 5, 2]);
//! assert_eq!(diamond.p_eulerian_polynomial(), vec![1, 1]);
//!
//! // Order-preserving maps: Ω(diamond, 5) = 105
//! assert_eq!(diamond.count_weak_order_preserving_dp(5), 105);
//!
//! // h*-vector = P-Eulerian polynomial for naturally labeled posets
//! assert_eq!(diamond.order_polytope_hstar(), vec![1, 1]);
//! ```

use crate::partition::Partition;

#[path = "weighted_order.rs"]
mod weighted_order;
pub use weighted_order::{
    OrderPolytopeMonomialWeight, OrderPolytopePolynomialWeight, WeightedOrderPolytopeError,
    WeightedOrderPolytopeSeries,
};

#[derive(Debug, Clone)]
struct FrontierStepPlan {
    parent_positions: Vec<usize>,
    keep_positions: Vec<usize>,
    enters_live: bool,
}

// ---------------------------------------------------------------------------
// Poset type
// ---------------------------------------------------------------------------

/// A finite poset on vertices `0..n`, stored as a Hasse diagram.
///
/// Cover relations are directed edges `(a, b)` meaning a < b (a is covered by b).
/// The poset is assumed to have no cycles (it is a DAG).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Poset {
    n: usize,
    /// Cover relations (Hasse diagram): (a, b) means a < b.
    covers: Vec<(usize, usize)>,
    /// Adjacency list: children[a] = {b : a < b is a cover}.
    children: Vec<Vec<usize>>,
    /// Reverse adjacency: parents[b] = {a : a < b is a cover}.
    parents: Vec<Vec<usize>>,
}

impl Poset {
    // -- Constructors -------------------------------------------------------

    /// Create a poset from cover relations, validating vertex indices and
    /// rejecting directed cycles.
    pub fn try_new(n: usize, covers: &[(usize, usize)]) -> Result<Self, String> {
        for &(a, b) in covers {
            if a >= n || b >= n {
                return Err(format!(
                    "cover relation ({a}, {b}) references a vertex outside 0..{n}"
                ));
            }
            if a == b {
                return Err(format!("cover relation ({a}, {b}) is a self-loop"));
            }
        }

        let poset = Self::new(n, covers);
        let mut indegree = poset.parents.iter().map(Vec::len).collect::<Vec<_>>();
        let mut queue = std::collections::VecDeque::new();
        for (vertex, &degree) in indegree.iter().enumerate() {
            if degree == 0 {
                queue.push_back(vertex);
            }
        }
        let mut visited = 0;
        while let Some(vertex) = queue.pop_front() {
            visited += 1;
            for &child in &poset.children[vertex] {
                indegree[child] -= 1;
                if indegree[child] == 0 {
                    queue.push_back(child);
                }
            }
        }
        if visited != n {
            return Err("cover relations contain a directed cycle".to_string());
        }
        Ok(poset)
    }

    /// Create a poset from cover relations.
    ///
    /// Each pair `(a, b)` means a < b. The input should be a Hasse diagram
    /// (no transitive edges), though redundant edges are harmless.
    pub fn new(n: usize, covers: &[(usize, usize)]) -> Self {
        let mut children = vec![Vec::new(); n];
        let mut parents = vec![Vec::new(); n];
        let mut deduped = Vec::new();
        let mut seen = std::collections::BTreeSet::new();

        for &(a, b) in covers {
            if a >= n || b >= n || a == b {
                continue;
            }
            if seen.insert((a, b)) {
                children[a].push(b);
                parents[b].push(a);
                deduped.push((a, b));
            }
        }

        Poset {
            n,
            covers: deduped,
            children,
            parents,
        }
    }

    /// Chain poset: 0 < 1 < 2 < ... < (n-1).
    pub fn chain(n: usize) -> Self {
        let covers: Vec<_> = (0..n.saturating_sub(1)).map(|i| (i, i + 1)).collect();
        Poset::new(n, &covers)
    }

    /// Antichain poset on n elements (no relations).
    pub fn antichain(n: usize) -> Self {
        Poset::new(n, &[])
    }

    /// Fence (zigzag) poset: 0 < 1 > 2 < 3 > 4 < ...
    ///
    /// Covers: (0,1), (2,1), (2,3), (4,3), (4,5), ...
    pub fn fence(n: usize) -> Self {
        let mut covers = Vec::new();
        for i in 0..n.saturating_sub(1) {
            if i % 2 == 0 {
                covers.push((i, i + 1));
            } else {
                covers.push((i + 1, i));
            }
        }
        Poset::new(n, &covers)
    }

    /// Fence/zig-zag poset from a binary comparison word.
    ///
    /// The word has length `n` and the resulting poset has elements
    /// `0, 1, ..., n`.  At position `i`, the letters `R`, `1`, and `<`
    /// mean `i < i+1`, while `L`, `0`, and `>` mean `i+1 < i`.
    ///
    /// Thus `zig_zag_from_word("RLR")` is the same as [`Poset::fence(4)`].
    pub fn zig_zag_from_word(word: &str) -> Result<Self, String> {
        let mut covers = Vec::with_capacity(word.chars().count());
        for (i, ch) in word.chars().enumerate() {
            match ch {
                'R' | 'r' | '1' | '<' => covers.push((i, i + 1)),
                'L' | 'l' | '0' | '>' => covers.push((i + 1, i)),
                _ => {
                    return Err(format!(
                        "invalid zig-zag word letter '{ch}' at position {i}; expected L/R"
                    ));
                }
            }
        }
        Ok(Poset::new(word.chars().count() + 1, &covers))
    }

    /// Alias for [`Poset::zig_zag_from_word`].
    pub fn fence_from_word(word: &str) -> Result<Self, String> {
        Self::zig_zag_from_word(word)
    }

    /// Generalized snake poset from a word in `L` and `R`.
    ///
    /// This follows the convention of Braun--Jal: a word
    /// `epsilon w_1 ... w_n` defines a naturally labeled width-two poset on
    /// `2(n+1)` elements.  The two chains are
    /// `0 < 2 < ... < 2n` and `1 < 3 < ... < 2n+1`.  In addition, for
    /// `i = 1, ..., n`, the letter `R` adds the cover
    /// `2(n+1-i)-1 < 2(n+1-i)`, while the letter `L` adds the cover
    /// `2(n-i) < 2(n-i+2)-1` in zero-based labels.
    ///
    /// The resulting labeling is natural, so its `P`-Eulerian polynomial is
    /// also the `h*`-polynomial of the corresponding order polytope.
    pub fn generalized_snake_from_word(word: &str) -> Result<Self, String> {
        let n = word.chars().count();
        let num_elements = 2 * (n + 1);
        let mut covers = Vec::with_capacity(3 * n);

        for j in 0..n {
            covers.push((2 * j, 2 * j + 2));
            covers.push((2 * j + 1, 2 * j + 3));
        }

        for (idx, ch) in word.chars().enumerate() {
            let i = idx + 1;
            let (lower_one_based, upper_one_based) = match ch {
                'R' | 'r' | '1' | '<' => {
                    let lower = 2 * (n + 1 - i);
                    (lower, lower + 1)
                }
                'L' | 'l' | '0' | '>' => (2 * (n - i) + 1, 2 * (n - i + 2)),
                _ => {
                    return Err(format!(
                        "invalid generalized snake word letter '{ch}' at position {idx}; expected L/R"
                    ));
                }
            };
            covers.push((lower_one_based - 1, upper_one_based - 1));
        }

        Ok(Poset::new(num_elements, &covers))
    }

    /// Alias for [`Poset::generalized_snake_from_word`].
    pub fn snake_from_word(word: &str) -> Result<Self, String> {
        Self::generalized_snake_from_word(word)
    }

    /// Poset from a (skew) Young diagram λ/μ.
    ///
    /// Boxes are labeled 0..k in reading order (left to right, top to bottom).
    /// Box A < Box B if A is directly left of B or directly above B.
    pub fn from_skew_shape(lambda: &Partition, mu: &Partition) -> Self {
        let boxes = lambda.skew_diagram_boxes(mu);
        let n = boxes.len();
        if n == 0 {
            return Poset::new(0, &[]);
        }

        // Map (row, col) -> index
        let mut box_idx = std::collections::HashMap::new();
        for (i, &(r, c)) in boxes.iter().enumerate() {
            box_idx.insert((r, c), i);
        }

        let mut covers = Vec::new();
        for (i, &(r, c)) in boxes.iter().enumerate() {
            // Right neighbor
            if let Some(&j) = box_idx.get(&(r, c + 1)) {
                covers.push((i, j));
            }
            // Below neighbor
            if let Some(&j) = box_idx.get(&(r + 1, c)) {
                covers.push((i, j));
            }
        }

        Poset::new(n, &covers)
    }

    /// Poset from a straight shape λ (special case of skew with empty inner).
    pub fn from_shape(lambda: &Partition) -> Self {
        Self::from_skew_shape(lambda, &Partition::empty())
    }

    // -- Accessors ----------------------------------------------------------

    /// Number of elements.
    pub fn num_elements(&self) -> usize {
        self.n
    }

    /// Cover relations.
    pub fn covers(&self) -> &[(usize, usize)] {
        &self.covers
    }

    /// Minimal elements (no parents in Hasse diagram).
    pub fn minimal_elements(&self) -> Vec<usize> {
        (0..self.n)
            .filter(|&v| self.parents[v].is_empty())
            .collect()
    }

    /// Maximal elements (no children in Hasse diagram).
    pub fn maximal_elements(&self) -> Vec<usize> {
        (0..self.n)
            .filter(|&v| self.children[v].is_empty())
            .collect()
    }

    /// In-degree of element v in the Hasse diagram.
    pub fn in_degree(&self, v: usize) -> usize {
        self.parents[v].len()
    }

    // -- Linear extensions --------------------------------------------------

    /// All linear extensions of the poset.
    ///
    /// A linear extension is a permutation `σ` of `0..n` such that
    /// a < b in the poset implies σ^{-1}(a) < σ^{-1}(b) (i.e., a appears
    /// before b in the sequence).
    ///
    /// Uses Kahn's algorithm variant: at each step, choose any element
    /// whose in-degree (among remaining elements) is 0.
    pub fn linear_extensions(&self) -> Vec<Vec<usize>> {
        let mut result = Vec::new();
        let mut in_deg: Vec<usize> = (0..self.n).map(|v| self.parents[v].len()).collect();
        let mut current = Vec::with_capacity(self.n);
        let mut used = vec![false; self.n];

        self.linext_rec(&mut in_deg, &mut current, &mut used, &mut result);
        result
    }

    fn linext_rec(
        &self,
        in_deg: &mut Vec<usize>,
        current: &mut Vec<usize>,
        used: &mut Vec<bool>,
        result: &mut Vec<Vec<usize>>,
    ) {
        if current.len() == self.n {
            result.push(current.clone());
            return;
        }

        for v in 0..self.n {
            if !used[v] && in_deg[v] == 0 {
                used[v] = true;
                current.push(v);
                // Decrease in-degree of children
                for &c in &self.children[v] {
                    in_deg[c] -= 1;
                }

                self.linext_rec(in_deg, current, used, result);

                // Restore
                current.pop();
                used[v] = false;
                for &c in &self.children[v] {
                    in_deg[c] += 1;
                }
            }
        }
    }

    /// Number of linear extensions.
    pub fn num_linear_extensions(&self) -> usize {
        self.linear_extensions().len()
    }

    // -- Order ideals and rowmotion -----------------------------------------

    /// Check whether `subset` is an order ideal.
    ///
    /// A subset `I` is an order ideal if `x ∈ I` and `y < x` imply `y ∈ I`.
    /// Returns `false` if `subset` contains an out-of-range element or a
    /// repeated element.
    pub fn is_order_ideal(&self, subset: &[usize]) -> bool {
        let Some(mask) = self.subset_mask(subset) else {
            return false;
        };

        for v in 0..self.n {
            if mask[v] && self.parents[v].iter().any(|&p| !mask[p]) {
                return false;
            }
        }
        true
    }

    /// All order ideals of the poset.
    ///
    /// Each ideal is returned as a sorted vector of vertex labels.  The list
    /// is sorted first by cardinality and then lexicographically.
    pub fn order_ideals(&self) -> Vec<Vec<usize>> {
        let topo = self.topological_order();
        let mut in_ideal = vec![false; self.n];
        let mut ideals = Vec::new();
        self.order_ideals_rec(0, &topo, &mut in_ideal, &mut ideals);
        ideals.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        ideals
    }

    fn order_ideals_rec(
        &self,
        index: usize,
        topo: &[usize],
        in_ideal: &mut Vec<bool>,
        ideals: &mut Vec<Vec<usize>>,
    ) {
        if index == topo.len() {
            ideals.push(Self::mask_to_subset(in_ideal));
            return;
        }

        let v = topo[index];
        self.order_ideals_rec(index + 1, topo, in_ideal, ideals);

        if self.parents[v].iter().all(|&p| in_ideal[p]) {
            in_ideal[v] = true;
            self.order_ideals_rec(index + 1, topo, in_ideal, ideals);
            in_ideal[v] = false;
        }
    }

    /// The order ideal generated by `generators`.
    ///
    /// This is the smallest order ideal containing all listed elements.
    /// Panics if a generator is out of range.
    pub fn order_ideal_generated_by(&self, generators: &[usize]) -> Vec<usize> {
        let mut mask = vec![false; self.n];
        let mut stack = generators.to_vec();

        while let Some(v) = stack.pop() {
            assert!(v < self.n, "order ideal generator {v} out of range");
            if mask[v] {
                continue;
            }
            mask[v] = true;
            stack.extend(self.parents[v].iter().copied());
        }

        Self::mask_to_subset(&mask)
    }

    /// Minimal elements outside an order ideal.
    ///
    /// Panics if `ideal` is not an order ideal.
    pub fn minimal_elements_outside_order_ideal(&self, ideal: &[usize]) -> Vec<usize> {
        let mask = self
            .subset_mask(ideal)
            .filter(|mask| self.is_order_ideal_mask(mask))
            .expect("rowmotion input must be an order ideal");

        (0..self.n)
            .filter(|&v| !mask[v] && self.parents[v].iter().all(|&p| mask[p]))
            .collect()
    }

    /// Rowmotion on order ideals.
    ///
    /// The rowmotion image of an ideal `I` is the ideal generated by the
    /// minimal elements of `P \ I`.
    ///
    /// Panics if `ideal` is not an order ideal.
    pub fn rowmotion_order_ideal(&self, ideal: &[usize]) -> Vec<usize> {
        let generators = self.minimal_elements_outside_order_ideal(ideal);
        self.order_ideal_generated_by(&generators)
    }

    /// The rowmotion orbit containing `ideal`.
    ///
    /// The returned orbit starts with `ideal` normalized as a sorted vector and
    /// does not repeat the initial ideal at the end.
    ///
    /// Panics if `ideal` is not an order ideal.
    pub fn rowmotion_orbit(&self, ideal: &[usize]) -> Vec<Vec<usize>> {
        let start_mask = self
            .subset_mask(ideal)
            .filter(|mask| self.is_order_ideal_mask(mask))
            .expect("rowmotion input must be an order ideal");
        let start = Self::mask_to_subset(&start_mask);

        let mut current = start.clone();
        let mut orbit = Vec::new();
        loop {
            orbit.push(current.clone());
            current = self.rowmotion_order_ideal(&current);
            if current == start {
                break;
            }
        }
        orbit
    }

    /// The rowmotion orbits on all order ideals.
    pub fn rowmotion_orbits(&self) -> Vec<Vec<Vec<usize>>> {
        use std::collections::BTreeMap;

        let ideals = self.order_ideals();
        let index: BTreeMap<Vec<usize>, usize> = ideals
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, ideal)| (ideal, i))
            .collect();
        let mut seen = vec![false; ideals.len()];
        let mut orbits = Vec::new();

        for (i, ideal) in ideals.iter().enumerate() {
            if seen[i] {
                continue;
            }

            let orbit = self.rowmotion_orbit(ideal);
            for member in &orbit {
                let j = *index
                    .get(member)
                    .expect("rowmotion image should be an order ideal");
                seen[j] = true;
            }
            orbits.push(orbit);
        }

        orbits
    }

    fn subset_mask(&self, subset: &[usize]) -> Option<Vec<bool>> {
        let mut mask = vec![false; self.n];
        for &v in subset {
            if v >= self.n || mask[v] {
                return None;
            }
            mask[v] = true;
        }
        Some(mask)
    }

    fn is_order_ideal_mask(&self, mask: &[bool]) -> bool {
        (0..self.n).all(|v| !mask[v] || self.parents[v].iter().all(|&p| mask[p]))
    }

    fn mask_to_subset(mask: &[bool]) -> Vec<usize> {
        mask.iter()
            .enumerate()
            .filter_map(|(v, &in_subset)| in_subset.then_some(v))
            .collect()
    }

    // -- Chain polynomial ---------------------------------------------------

    /// The chain polynomial of the poset.
    ///
    /// This is the f-polynomial of the order complex:
    ///
    /// ```text
    /// f_P(x) = sum_{i >= 0} c_i x^i,
    /// ```
    ///
    /// where `c_i` is the number of `i`-element chains in `P`. In particular,
    /// the constant term is always `1`, corresponding to the empty chain.
    ///
    /// Returns coefficients in ascending degree order.
    pub fn chain_polynomial(&self) -> Vec<i64> {
        if self.n == 0 {
            return vec![1];
        }

        let reach = self.reachability_matrix();
        let topo = self.topological_order();
        let mut chains_ending_at = vec![vec![0i128; self.n + 1]; self.n];

        for (j, &v) in topo.iter().enumerate() {
            chains_ending_at[v][1] = 1;
            for &u in &topo[..j] {
                if !reach[u][v] {
                    continue;
                }
                for len in 1..self.n {
                    chains_ending_at[v][len + 1] += chains_ending_at[u][len];
                }
            }
        }

        let mut coeffs = vec![0i128; self.n + 1];
        coeffs[0] = 1;
        for chains in &chains_ending_at {
            for len in 1..=self.n {
                coeffs[len] += chains[len];
            }
        }

        while coeffs.len() > 1 && *coeffs.last().unwrap() == 0 {
            coeffs.pop();
        }

        coeffs
            .into_iter()
            .map(|c| i64::try_from(c).expect("chain polynomial coefficient too large for i64"))
            .collect()
    }

    // -- Order-preserving maps ----------------------------------------------

    /// Count weakly order-preserving maps from the poset to {1, ..., k}.
    ///
    /// A map f: P → {1,...,k} is weakly order-preserving if a ≤ b in P implies f(a) ≤ f(b).
    /// The order polynomial Ω(P, k) counts these maps.
    ///
    /// Automatically relabels to natural labeling if needed. For better
    /// performance on larger posets, use [`count_weak_order_preserving_dp`].
    pub fn count_weak_order_preserving(&self, k: usize) -> usize {
        let p = self.natural_relabeling();
        if p.n == 0 {
            return 1;
        }
        let mut count = 0;
        let mut coloring = vec![0usize; p.n];
        p.order_map_rec(0, k, true, &mut coloring, &mut count);
        count
    }

    /// Count strictly order-preserving maps from the poset to {1, ..., k}.
    ///
    /// A map f: P → {1,...,k} is strictly order-preserving if a < b in P implies f(a) < f(b).
    /// The strict order polynomial Ω̄(P, k) counts these maps.
    ///
    /// Automatically relabels to natural labeling if needed. For better
    /// performance on larger posets, use [`count_strict_order_preserving_dp`].
    pub fn count_strict_order_preserving(&self, k: usize) -> usize {
        let p = self.natural_relabeling();
        if p.n == 0 {
            return 1;
        }
        let mut count = 0;
        let mut coloring = vec![0usize; p.n];
        p.order_map_rec(0, k, false, &mut coloring, &mut count);
        count
    }

    /// Backtracking helper. Requires natural labeling (all parents have index < v).
    fn order_map_rec(
        &self,
        v: usize,
        k: usize,
        weak: bool,
        coloring: &mut Vec<usize>,
        count: &mut usize,
    ) {
        if v == self.n {
            *count += 1;
            return;
        }

        // Determine lower bound from parents (all have index < v by natural labeling)
        let mut lo = 1;
        for &p in &self.parents[v] {
            let parent_val = coloring[p];
            let bound = if weak { parent_val } else { parent_val + 1 };
            if bound > lo {
                lo = bound;
            }
        }

        for c in lo..=k {
            coloring[v] = c;
            self.order_map_rec(v + 1, k, weak, coloring, count);
        }
    }

    // -- Frontier DP for order-preserving maps --------------------------------

    fn frontier_step_plans(&self) -> Vec<FrontierStepPlan> {
        let n = self.n;
        if n == 0 {
            return Vec::new();
        }

        debug_assert!(self.is_naturally_labeled());

        let mut max_child: Vec<Option<usize>> = vec![None; n];
        for &(a, b) in &self.covers {
            match max_child[a] {
                None => max_child[a] = Some(b),
                Some(cur) if b > cur => max_child[a] = Some(b),
                _ => {}
            }
        }

        let mut live: Vec<usize> = Vec::new();
        let mut live_index = vec![usize::MAX; n];
        let mut plans = Vec::with_capacity(n);

        for v in 0..n {
            let parent_positions = self.parents[v]
                .iter()
                .map(|&p| {
                    let pos = live_index[p];
                    debug_assert_ne!(pos, usize::MAX);
                    pos
                })
                .collect();

            let mut keep_positions = Vec::with_capacity(live.len());
            let mut next_live = Vec::with_capacity(live.len() + 1);
            for (i, &u) in live.iter().enumerate() {
                if max_child[u] != Some(v) {
                    keep_positions.push(i);
                    next_live.push(u);
                }
            }

            let enters_live = max_child[v].is_some();
            if enters_live {
                next_live.push(v);
            }

            for &u in &live {
                live_index[u] = usize::MAX;
            }
            for (i, &u) in next_live.iter().enumerate() {
                live_index[u] = i;
            }
            live = next_live;

            plans.push(FrontierStepPlan {
                parent_positions,
                keep_positions,
                enters_live,
            });
        }

        plans
    }

    fn count_order_preserving_dp(&self, k: usize, weak: bool) -> usize {
        use std::collections::HashMap;

        let n = self.n;
        if n == 0 {
            return 1;
        }
        if k == 0 {
            return 0;
        }

        debug_assert!(self.is_naturally_labeled());

        let delta: usize = if weak { 0 } else { 1 };
        let plans = self.frontier_step_plans();

        let mut dp: HashMap<Vec<usize>, usize> = HashMap::new();
        dp.insert(Vec::new(), 1);

        for plan in &plans {
            let mut new_dp: HashMap<Vec<usize>, usize> = HashMap::new();

            for (state, &count) in &dp {
                let mut lo = 1usize;
                for &pos in &plan.parent_positions {
                    let bound = state[pos] + delta;
                    if bound > lo {
                        lo = bound;
                    }
                }

                if lo > k {
                    continue;
                }

                let mut base_state =
                    Vec::with_capacity(plan.keep_positions.len() + usize::from(plan.enters_live));
                for &i in &plan.keep_positions {
                    base_state.push(state[i]);
                }

                if !plan.enters_live {
                    let num_choices = k - lo + 1;
                    *new_dp.entry(base_state).or_insert(0) += count * num_choices;
                    continue;
                }

                let mut new_state = base_state;
                for c in lo..=k {
                    if new_state.len() == plan.keep_positions.len() {
                        new_state.push(c);
                    } else {
                        *new_state.last_mut().unwrap() = c;
                    }
                    *new_dp.entry(new_state.clone()).or_insert(0) += count;
                }
            }

            dp = new_dp;
        }

        dp.values().sum()
    }

    fn count_order_preserving_dp_bigint_natural(&self, k: usize, weak: bool) -> BigInt {
        if k == 0 {
            return BigInt::from(usize::from(self.n == 0));
        }
        sum_frontier_assignments(
            &self.frontier_step_plans(),
            1,
            k,
            !weak,
            std::iter::repeat(0),
        )
    }

    /// Count weakly order-preserving maps P → {1,...,k} using frontier DP.
    ///
    /// Automatically relabels the poset to natural labeling if needed.
    pub fn count_weak_order_preserving_dp(&self, k: usize) -> usize {
        let p = self.natural_relabeling();
        p.count_order_preserving_dp(k, true)
    }

    /// Count strictly order-preserving maps P → {1,...,k} using frontier DP.
    ///
    /// Automatically relabels the poset to natural labeling if needed.
    pub fn count_strict_order_preserving_dp(&self, k: usize) -> usize {
        let p = self.natural_relabeling();
        p.count_order_preserving_dp(k, false)
    }

    /// Count weakly order-preserving maps P → {1,...,k} exactly.
    ///
    /// Automatically relabels the poset to natural labeling if needed.
    pub fn count_weak_order_preserving_dp_bigint(&self, k: usize) -> BigInt {
        let p = self.natural_relabeling();
        p.count_order_preserving_dp_bigint_natural(k, true)
    }

    /// Count strictly order-preserving maps P → {1,...,k} exactly.
    ///
    /// Automatically relabels the poset to natural labeling if needed.
    pub fn count_strict_order_preserving_dp_bigint(&self, k: usize) -> BigInt {
        let p = self.natural_relabeling();
        p.count_order_preserving_dp_bigint_natural(k, false)
    }

    // -- Order polynomial ---------------------------------------------------

    /// Order polynomial as a vector of values [Ω(P,0), Ω(P,1), ..., Ω(P,n)].
    ///
    /// Since Ω(P,k) is a polynomial of degree n in k, evaluating at n+1 points
    /// determines it completely. Returns the values for Lagrange interpolation.
    pub fn order_polynomial_values(&self, max_k: usize) -> Vec<usize> {
        (0..=max_k)
            .map(|k| self.count_weak_order_preserving(k))
            .collect()
    }

    // -- P-Eulerian polynomial ----------------------------------------------

    /// The P-Eulerian polynomial (descent polynomial over linear extensions).
    ///
    /// For a naturally labeled poset P, the P-Eulerian polynomial is
    ///
    /// ```text
    /// W_P(t) = Σ_{σ ∈ L(P)} t^{des(σ)}
    /// ```
    ///
    /// where L(P) is the set of linear extensions and des(σ) counts descents
    /// (positions i where σ(i) > σ(i+1)).
    pub fn p_eulerian_polynomial(&self) -> Vec<i64> {
        if self.n == 0 {
            return vec![1];
        }

        let max_des = self.n.saturating_sub(1);
        let mut coeffs = vec![0i64; max_des + 1];
        let mut in_deg: Vec<usize> = (0..self.n).map(|v| self.parents[v].len()).collect();
        let mut current = Vec::with_capacity(self.n);
        let mut used = vec![false; self.n];

        self.p_eulerian_rec(&mut in_deg, &mut current, &mut used, &mut coeffs);

        // Trim trailing zeros
        while coeffs.len() > 1 && *coeffs.last().unwrap() == 0 {
            coeffs.pop();
        }
        coeffs
    }

    /// Streaming backtracking: count descents per extension without storing them.
    fn p_eulerian_rec(
        &self,
        in_deg: &mut Vec<usize>,
        current: &mut Vec<usize>,
        used: &mut Vec<bool>,
        coeffs: &mut Vec<i64>,
    ) {
        if current.len() == self.n {
            let des = (0..self.n.saturating_sub(1))
                .filter(|&i| current[i] > current[i + 1])
                .count();
            coeffs[des] += 1;
            return;
        }

        for v in 0..self.n {
            if !used[v] && in_deg[v] == 0 {
                used[v] = true;
                current.push(v);
                for &c in &self.children[v] {
                    in_deg[c] -= 1;
                }

                self.p_eulerian_rec(in_deg, current, used, coeffs);

                current.pop();
                used[v] = false;
                for &c in &self.children[v] {
                    in_deg[c] += 1;
                }
            }
        }
    }

    /// The P-Eulerian polynomial `W_P(t)` of a natural relabeling of the
    /// poset (so the result does not depend on the given labels) by a dynamic
    /// program over order ideals, returned with exact [`BigInt`] coefficients
    /// and trailing zero coefficients trimmed (so a nonempty poset has degree
    /// at most `n - 1`).
    ///
    /// The program stores, for every order ideal `I` reached so far and every
    /// element `x` that can be the last one appended, the descent-generating
    /// polynomial of the linear extensions of `I` ending in `x`.  Appending
    /// `y` after `x` creates a descent exactly when `y < x` in a natural
    /// labeling, so the labels only have to be compared, never enumerated.
    /// For one ideal all appended elements are served from running prefix
    /// sums over the last elements, so the cost per ideal is linear in its
    /// number of stored rows plus its number of addable elements.
    ///
    /// By Stanley's theorem this is the h*-polynomial of the order polytope
    /// (see [`Poset::order_polytope_hstar`]), but this route never evaluates
    /// order polynomials.  It is fast when the number of order ideals is
    /// moderate, for example for long narrow posets such as `k x m`
    /// rectangles, and it is exponential for wide posets (an antichain on `n`
    /// elements has `2^n` ideals).
    ///
    /// `max_states` bounds the total number of stored `(ideal, last element)`
    /// rows over the whole run; `None` removes the bound.  Exceeding it
    /// returns [`IdealDpError::StateLimitExceeded`].  Posets with more than
    /// [`IDEAL_DP_MAX_ELEMENTS`] elements are rejected with
    /// [`IdealDpError::TooManyElements`].
    ///
    /// Every table entry is at most `n!`, so `u128` arithmetic is exact (and
    /// used) for `n <= 34`; larger posets use [`BigInt`].
    ///
    /// ```
    /// use ehrcalc_foundations::poset::Poset;
    /// use num_bigint::BigInt;
    ///
    /// let diamond = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
    /// let w = diamond.p_eulerian_polynomial_ideal_dp(None).unwrap();
    /// assert_eq!(w, vec![BigInt::from(1), BigInt::from(1)]);
    /// ```
    pub fn p_eulerian_polynomial_ideal_dp(
        &self,
        max_states: Option<usize>,
    ) -> Result<Vec<BigInt>, IdealDpError> {
        if self.n == 0 {
            return Ok(vec![BigInt::one()]);
        }
        if self.n > IDEAL_DP_MAX_ELEMENTS {
            return Err(IdealDpError::TooManyElements {
                elements: self.n,
                max: IDEAL_DP_MAX_ELEMENTS,
            });
        }
        let natural = self.natural_relabeling();
        let limit = max_states.unwrap_or(usize::MAX);
        match self.n.div_ceil(64) {
            1 => natural.ideal_dp_dispatch::<1>(limit),
            2 => natural.ideal_dp_dispatch::<2>(limit),
            3..=4 => natural.ideal_dp_dispatch::<4>(limit),
            5..=8 => natural.ideal_dp_dispatch::<8>(limit),
            _ => natural.ideal_dp_dispatch::<16>(limit),
        }
    }

    /// Pick the coefficient type: `u128` is exact while `n! < 2^128`.
    fn ideal_dp_dispatch<const W: usize>(&self, limit: usize) -> Result<Vec<BigInt>, IdealDpError> {
        if self.n <= IDEAL_DP_U128_MAX_ELEMENTS {
            ideal_dp::<W, u128>(&self.parents, self.n, limit)
        } else {
            ideal_dp::<W, BigInt>(&self.parents, self.n, limit)
        }
    }

    // -- Order polytope Ehrhart theory ----------------------------------------

    /// Compute the Ehrhart polynomial of the order polytope O(P).
    ///
    /// The order polytope O(P) ⊂ [0,1]^n has the property that its
    /// lattice points at dilation t are order-preserving maps P → {0,...,t},
    /// so Ehr(O(P), t) = Ω(P, t+1) (the order polynomial shifted by 1).
    ///
    /// Uses Stanley reciprocity: Ω̄(P, k) = (-1)^n Ω(P, -k), where Ω̄
    /// counts strict order-preserving maps. This provides evaluation
    /// points at negative dilations for free, halving the computation.
    ///
    /// Uses frontier DP internally for fast lattice point counting.
    ///
    /// Returns rational coefficients as `Ratio<BigInt>` in ascending degree order.
    pub fn order_polytope_ehrhart(&self) -> Vec<BigRat> {
        let d = self.n; // dimension of O(P)
        if d == 0 {
            return vec![BigRat::one()];
        }

        // Relabel once for the DP
        let p = self.natural_relabeling();

        let num_positive = (d + 2) / 2; // ceil((d+1)/2)
        let num_negative = d.div_ceil(2); // floor((d+1)/2)
        let sign = if d.is_multiple_of(2) {
            BigInt::one()
        } else {
            -BigInt::one()
        };

        let mut points: Vec<i64> = Vec::with_capacity(d + 1);
        let mut values: Vec<BigInt> = Vec::with_capacity(d + 1);

        // Positive evaluations: Ehr(t) = Ω(P, t+1)
        for t in 0..num_positive {
            let val = p.count_order_preserving_dp_bigint_natural(t + 1, true);
            points.push(t as i64);
            values.push(val);
        }

        // Negative evaluations via Stanley reciprocity:
        // Ehr(-k) = (-1)^n * Ω̄(P, k-1) for k ≥ 1.
        for k in 1..=num_negative {
            let strict_val = p.count_order_preserving_dp_bigint_natural(k - 1, false);
            let ehr_neg = sign.clone() * strict_val;
            points.push(-(k as i64));
            values.push(ehr_neg);
        }

        lagrange_interpolation_big(&points, &values)
    }

    /// Compute the h*-vector of the order polytope O(P).
    ///
    /// The h*-vector is obtained from the Ehrhart polynomial via the
    /// standard conversion. By Stanley's theorem, for naturally labeled
    /// posets, h*_i equals the number of linear extensions with exactly
    /// i descents (i.e., the P-Eulerian polynomial).
    pub fn order_polytope_hstar(&self) -> Vec<i64> {
        let ehrhart = self.order_polytope_ehrhart();
        let d = self.n;
        if d == 0 {
            return vec![1];
        }

        // h*_i = sum_{k=0}^{i} (-1)^k * C(d+1, k) * Ehr(i-k)
        let mut hstar = Vec::with_capacity(d + 1);
        for i in 0..=d {
            let mut val = BigRat::zero();
            for k in 0..=i {
                let binom = BigRat::from(binomial_big(d + 1, k));
                let sign = if k % 2 == 0 {
                    BigRat::one()
                } else {
                    -BigRat::one()
                };
                let ehr = eval_big_poly(&ehrhart, (i - k) as i64);
                val += sign * binom * ehr;
            }
            assert!(val.is_integer(), "h*-vector entry not integer at i={}", i);
            hstar.push(
                val.to_integer()
                    .to_i64()
                    .expect("h* entry too large for i64"),
            );
        }
        // Trim trailing zeros
        while hstar.len() > 1 && *hstar.last().unwrap() == 0 {
            hstar.pop();
        }
        hstar
    }

    // -- k-alternating poset --------------------------------------------------

    /// Construct the poset whose linear extensions are exactly the
    /// k-alternating permutations of [n].
    ///
    /// A k-alternating permutation has descents exactly at positions
    /// divisible by k. The poset enforces:
    /// - At ascent positions j (k ∤ j): element at position j < element at position j+1
    /// - At descent positions j (k | j): element at position j > element at position j+1
    ///
    /// This is NOT a poset on [n] directly; it's the "zig-zag" poset
    /// on positions {1,...,n} where covers encode the required comparisons.
    /// Linear extensions of this poset correspond to k-alternating permutations.
    pub fn k_alternating(n: usize, k: usize) -> Self {
        // The poset is on positions {0, ..., n-1} (0-indexed).
        // For each adjacent pair (j, j+1):
        //   If position (j+1) is NOT a descent (ascent): j < j+1 in poset
        //   If position (j+1) IS a descent (k | (j+1)): j+1 < j in poset
        let mut covers = Vec::new();
        for j in 0..(n - 1) {
            let pos = j + 1; // 1-indexed position
            if pos % k == 0 {
                // descent at position pos: value at pos > value at pos+1
                // so position j+1 < position j in the poset
                covers.push((j + 1, j));
            } else {
                // ascent: position j < position j+1
                covers.push((j, j + 1));
            }
        }
        Poset::new(n, &covers)
    }

    // -- Dual / opposite poset ----------------------------------------------

    /// The dual (opposite) poset: reverse all relations.
    pub fn dual(&self) -> Self {
        let reversed: Vec<_> = self.covers.iter().map(|&(a, b)| (b, a)).collect();
        Poset::new(self.n, &reversed)
    }

    // -- Natural labeling ---------------------------------------------------

    /// Check if the poset is naturally labeled: a < b implies a < b as integers.
    pub fn is_naturally_labeled(&self) -> bool {
        self.covers.iter().all(|&(a, b)| a < b)
    }

    /// Return an isomorphic poset with a natural labeling (every cover a < b
    /// has a < b as integers). Uses topological sort.
    ///
    /// If the poset is already naturally labeled, returns a clone.
    pub fn natural_relabeling(&self) -> Self {
        self.natural_relabeling_with_permutation().0
    }

    /// Return a naturally labeled copy and the permutation taking each original
    /// vertex to its label in that copy. Naturally labeled inputs use the identity.
    pub fn natural_relabeling_with_permutation(&self) -> (Self, Vec<usize>) {
        if self.is_naturally_labeled() {
            return (self.clone(), (0..self.n).collect());
        }
        let topo = self.topological_order();
        let mut new_label = vec![0usize; self.n];
        for (pos, &v) in topo.iter().enumerate() {
            new_label[v] = pos;
        }
        let new_covers: Vec<_> = self
            .covers
            .iter()
            .map(|&(a, b)| (new_label[a], new_label[b]))
            .collect();
        (Poset::new(self.n, &new_covers), new_label)
    }

    /// Reduce to Hasse diagram by removing transitive edges.
    ///
    /// If the input has edges a→b and a→c→b, the edge a→b is transitive
    /// and is removed.
    pub fn to_hasse_diagram(&self) -> Self {
        // Compute transitive closure via reachability
        let reach = self.reachability_matrix();

        // An edge (a, b) is a cover iff there is no c with a < c < b
        let hasse_covers: Vec<_> = self
            .covers
            .iter()
            .copied()
            .filter(|&(a, b)| !self.children[a].iter().any(|&c| c != b && reach[c][b]))
            .collect();

        Poset::new(self.n, &hasse_covers)
    }

    /// Transitive closure of the Hasse diagram, used internally by the
    /// order-complex and Hasse-reduction routines.
    fn reachability_matrix(&self) -> Vec<Vec<bool>> {
        let mut reach = vec![vec![false; self.n]; self.n];
        let topo = self.topological_order();

        for &v in topo.iter().rev() {
            for &c in &self.children[v] {
                reach[v][c] = true;
                let child_reach = reach[c].clone();
                for (target, is_reachable) in child_reach.into_iter().enumerate() {
                    if is_reachable {
                        reach[v][target] = true;
                    }
                }
            }
        }

        reach
    }

    fn topological_order(&self) -> Vec<usize> {
        let mut in_deg: Vec<usize> = (0..self.n).map(|v| self.parents[v].len()).collect();
        let mut queue: Vec<usize> = (0..self.n).filter(|&v| in_deg[v] == 0).collect();
        let mut order = Vec::with_capacity(self.n);

        while let Some(v) = queue.pop() {
            order.push(v);
            for &c in &self.children[v] {
                in_deg[c] -= 1;
                if in_deg[c] == 0 {
                    queue.push(c);
                }
            }
        }
        order
    }
}

impl std::fmt::Display for Poset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Poset(n={}, covers={})", self.n, self.covers.len())
    }
}

// ---------------------------------------------------------------------------
// Helper functions for Ehrhart computation (BigRational — no overflow)
// ---------------------------------------------------------------------------

use num_bigint::BigInt;
use num_rational::Ratio;
use num_traits::{One, ToPrimitive, Zero};

type BigRat = Ratio<BigInt>;

// Sum a monomial over maps into the inclusive interval of actual coordinates.
// The plans and exponents use the same natural vertex order.
fn sum_frontier_assignments(
    plans: &[FrontierStepPlan],
    first: usize,
    last: usize,
    strict: bool,
    exponents: impl Iterator<Item = u32>,
) -> BigInt {
    use std::collections::HashMap;

    let mut layer = HashMap::from([(Vec::new(), BigInt::one())]);
    for (plan, exponent) in plans.iter().zip(exponents) {
        // For a vertex that leaves immediately, one suffix sum covers all
        // choices with the same outgoing state. Unit weights need no table.
        let mut factors = Vec::new();
        if exponent > 0 {
            factors.extend((0..=last).map(|value| BigInt::from(value).pow(exponent)));
            if !plan.enters_live {
                for value in (0..last).rev() {
                    let (left, right) = factors.split_at_mut(value + 1);
                    left[value] += &right[0];
                }
            }
        }

        let mut next = HashMap::<_, BigInt>::new();
        for (state, count) in layer {
            let mut lower = first.max(usize::from(exponent > 0));
            if let Some(parent) = plan.parent_positions.iter().map(|&i| state[i]).max() {
                if strict && parent == last {
                    continue;
                }
                lower = lower.max(parent + usize::from(strict));
            }
            if lower > last {
                continue;
            }

            let mut key =
                Vec::with_capacity(plan.keep_positions.len() + usize::from(plan.enters_live));
            key.extend(plan.keep_positions.iter().map(|&i| state[i]));
            if plan.enters_live {
                for value in lower..=last {
                    key.push(value);
                    let entry = next.entry(key.clone()).or_default();
                    if let Some(factor) = factors.get(value) {
                        *entry += &count * factor;
                    } else {
                        *entry += &count;
                    }
                    key.pop();
                }
            } else if exponent == 0 {
                *next.entry(key).or_default() += count * (last - lower + 1);
            } else {
                *next.entry(key).or_default() += count * &factors[lower];
            }
        }
        if next.is_empty() {
            return BigInt::zero();
        }
        layer = next;
    }
    layer.into_values().sum()
}

/// Evaluate a polynomial with BigRational coefficients at an integer point.
fn eval_big_poly(coeffs: &[BigRat], x: i64) -> BigRat {
    let x = BigRat::from(BigInt::from(x));
    let mut result = BigRat::zero();
    let mut x_pow = BigRat::one();
    for c in coeffs {
        result += c * &x_pow;
        x_pow *= &x;
    }
    result
}

/// Lagrange interpolation with integer points and values.
/// Returns exact rational coefficients using BigRational (no overflow).
fn lagrange_interpolation_big(points: &[i64], values: &[BigInt]) -> Vec<BigRat> {
    let n = points.len();
    let pts: Vec<BigInt> = points.iter().map(|&x| BigInt::from(x)).collect();
    let mut dd: Vec<BigRat> = values.iter().cloned().map(BigRat::from).collect();

    // Newton's divided differences
    for j in 1..n {
        for i in (j..n).rev() {
            let diff = &dd[i] - &dd[i - 1];
            let x_diff = BigRat::from(&pts[i] - &pts[i - j]);
            dd[i] = diff / x_diff;
        }
    }

    // Convert from Newton form to standard polynomial
    // p(x) = dd[0] + dd[1]*(x-x0) + dd[2]*(x-x0)*(x-x1) + ...
    let mut coeffs: Vec<BigRat> = vec![BigRat::zero(); n];
    coeffs[0] = dd[n - 1].clone();
    for i in (0..n - 1).rev() {
        let neg_pt = BigRat::from(-&pts[i]);
        for j in (0..n - 1).rev() {
            let c = coeffs[j].clone();
            coeffs[j + 1] = &coeffs[j + 1] + &c;
            coeffs[j] = c * &neg_pt;
        }
        coeffs[0] = &coeffs[0] + &dd[i];
    }
    coeffs
}

fn binomial_big(n: usize, k: usize) -> BigInt {
    if k > n {
        return BigInt::zero();
    }
    let k = k.min(n - k);
    let mut result = BigInt::one();
    for i in 0..k {
        result = result * BigInt::from(n - i) / BigInt::from(i + 1);
    }
    result
}

// ---------------------------------------------------------------------------
// Order-ideal dynamic program for the P-Eulerian polynomial
// ---------------------------------------------------------------------------

/// Largest poset size accepted by [`Poset::p_eulerian_polynomial_ideal_dp`].
pub const IDEAL_DP_MAX_ELEMENTS: usize = 1024;

/// `34! < 2^128 < 35!`, so `u128` table entries (each at most `n!`) are exact
/// up to this many elements.
const IDEAL_DP_U128_MAX_ELEMENTS: usize = 34;

/// Failure of the order-ideal dynamic program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdealDpError {
    /// More than `max_states` `(ideal, last element)` rows were needed.
    StateLimitExceeded { max_states: usize },
    /// The poset has more than `max` elements.
    TooManyElements { elements: usize, max: usize },
}

impl std::fmt::Display for IdealDpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StateLimitExceeded { max_states } => write!(
                f,
                "order-ideal dynamic program exceeded the limit of {max_states} states"
            ),
            Self::TooManyElements { elements, max } => write!(
                f,
                "order-ideal dynamic program supports at most {max} elements, got {elements}"
            ),
        }
    }
}

impl std::error::Error for IdealDpError {}

/// Cheap multiplicative hasher for bitset keys (the keys are not adversarial).
#[derive(Default)]
struct MaskHasher(u64);

impl std::hash::Hasher for MaskHasher {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(word));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

/// Descent-generating polynomial of the linear extensions of one ideal that
/// end in `last` (coefficient `d` counts extensions with `d` descents).
struct IdealRow<C> {
    last: usize,
    counts: Vec<C>,
}

type IdealLayer<const W: usize, C> = std::collections::HashMap<
    [u64; W],
    Vec<IdealRow<C>>,
    std::hash::BuildHasherDefault<MaskHasher>,
>;

fn mask_contains<const W: usize>(mask: &[u64; W], element: usize) -> bool {
    mask[element / 64] >> (element % 64) & 1 == 1
}

fn mask_insert<const W: usize>(mask: &mut [u64; W], element: usize) {
    mask[element / 64] |= 1 << (element % 64);
}

fn mask_is_subset<const W: usize>(small: &[u64; W], large: &[u64; W]) -> bool {
    small.iter().zip(large).all(|(s, l)| s & !l == 0)
}

/// Layer-by-layer DP over order ideals of a naturally labeled poset given by
/// its parent lists.  Layer `k` holds the ideals with `k` elements.
fn ideal_dp<const W: usize, C>(
    parents: &[Vec<usize>],
    n: usize,
    limit: usize,
) -> Result<Vec<BigInt>, IdealDpError>
where
    C: Clone
        + Zero
        + One
        + Into<BigInt>
        + for<'a> std::ops::AddAssign<&'a C>
        + for<'a> std::ops::SubAssign<&'a C>,
{
    let mut below = vec![[0u64; W]; n];
    for (element, lower) in parents.iter().enumerate() {
        for &p in lower {
            mask_insert(&mut below[element], p);
        }
    }

    let mut states = 0usize;
    let charge = |states: &mut usize| -> Result<(), IdealDpError> {
        *states += 1;
        if *states > limit {
            Err(IdealDpError::StateLimitExceeded { max_states: limit })
        } else {
            Ok(())
        }
    };

    // Ideals with one element: the minimal elements, with no descent yet.
    let mut layer: IdealLayer<W, C> = IdealLayer::default();
    for (element, lower) in below.iter().enumerate() {
        if lower.iter().all(|&word| word == 0) {
            charge(&mut states)?;
            let mut mask = [0u64; W];
            mask_insert(&mut mask, element);
            layer.insert(
                mask,
                vec![IdealRow {
                    last: element,
                    counts: vec![C::one()],
                }],
            );
        }
    }

    for _ in 1..n {
        let mut next: IdealLayer<W, C> = IdealLayer::default();
        for (mask, mut rows) in layer {
            rows.sort_unstable_by_key(|row| row.last);
            let len = rows[0].counts.len();
            let mut total = vec![C::zero(); len];
            for row in &rows {
                for (sum, value) in total.iter_mut().zip(&row.counts) {
                    *sum += value;
                }
            }
            // `lower` sums the rows whose last element is below the new one;
            // the other rows create one more descent.
            let mut lower = vec![C::zero(); len];
            let mut consumed = 0;
            for (y, below_y) in below.iter().enumerate() {
                if mask_contains(&mask, y) || !mask_is_subset(below_y, &mask) {
                    continue;
                }
                while consumed < rows.len() && rows[consumed].last < y {
                    for (sum, value) in lower.iter_mut().zip(&rows[consumed].counts) {
                        *sum += value;
                    }
                    consumed += 1;
                }
                let mut counts = Vec::with_capacity(len + 1);
                for d in 0..=len {
                    let mut value = if d < len { lower[d].clone() } else { C::zero() };
                    if d > 0 {
                        value += &total[d - 1];
                        value -= &lower[d - 1];
                    }
                    counts.push(value);
                }
                charge(&mut states)?;
                let mut target = mask;
                mask_insert(&mut target, y);
                next.entry(target)
                    .or_default()
                    .push(IdealRow { last: y, counts });
            }
        }
        layer = next;
    }

    let mut result = vec![BigInt::zero(); n];
    for row in layer.into_values().flatten() {
        for (sum, value) in result.iter_mut().zip(row.counts) {
            *sum += value.into();
        }
    }
    while result.len() > 1 && result.last().is_some_and(Zero::is_zero) {
        result.pop();
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // -- Linear extension tests (Mathematica-verified) --

    #[test]
    fn test_chain_linext() {
        // Chain 0 < 1 < 2: one linear extension [0, 1, 2]
        let p = Poset::chain(3);
        assert_eq!(p.num_linear_extensions(), 1);
    }

    #[test]
    fn test_antichain_linext() {
        // Antichain on 3: all 6 permutations
        let p = Poset::antichain(3);
        assert_eq!(p.num_linear_extensions(), 6);
    }

    #[test]
    fn test_diamond_linext() {
        // Diamond: 0<1, 0<2, 1<3, 2<3 → 2 linear extensions
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(p.num_linear_extensions(), 2);
    }

    #[test]
    fn test_v_poset_linext() {
        // V: 0<1, 0<2 → 2 linear extensions (but Mathematica says 2 with 1-indexed)
        // Actually: [0,1,2] and [0,2,1]
        let p = Poset::new(3, &[(0, 1), (0, 2)]);
        let exts = p.linear_extensions();
        assert_eq!(exts.len(), 2);
    }

    #[test]
    fn test_n_poset_linext() {
        // N-poset: 0<1, 0<2, 2<3 → 3 linear extensions
        let p = Poset::new(4, &[(0, 1), (0, 2), (2, 3)]);
        assert_eq!(p.num_linear_extensions(), 3);
    }

    #[test]
    fn test_fence_linext() {
        // Fence 4: 0<1, 2<1, 2<3 → 5 linear extensions
        let p = Poset::new(4, &[(0, 1), (2, 1), (2, 3)]);
        assert_eq!(p.num_linear_extensions(), 5);
    }

    // -- Order ideal and rowmotion tests --

    #[test]
    fn test_order_ideals_chain() {
        let p = Poset::chain(3);
        assert_eq!(
            p.order_ideals(),
            vec![vec![], vec![0], vec![0, 1], vec![0, 1, 2]]
        );
    }

    #[test]
    fn test_order_ideals_v_poset() {
        let p = Poset::new(3, &[(0, 2), (1, 2)]);
        assert_eq!(
            p.order_ideals(),
            vec![vec![], vec![0], vec![1], vec![0, 1], vec![0, 1, 2]]
        );

        assert!(p.is_order_ideal(&[0, 1]));
        assert!(p.is_order_ideal(&[0, 1, 2]));
        assert!(!p.is_order_ideal(&[2]));
        assert!(!p.is_order_ideal(&[0, 0]));
        assert!(!p.is_order_ideal(&[3]));
    }

    #[test]
    fn test_order_ideal_generated_by() {
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(p.order_ideal_generated_by(&[]), Vec::<usize>::new());
        assert_eq!(p.order_ideal_generated_by(&[1]), vec![0, 1]);
        assert_eq!(p.order_ideal_generated_by(&[2]), vec![0, 2]);
        assert_eq!(p.order_ideal_generated_by(&[3]), vec![0, 1, 2, 3]);
    }

    #[test]
    fn test_rowmotion_chain_orbit() {
        let p = Poset::chain(3);
        assert_eq!(p.rowmotion_order_ideal(&[]), vec![0]);
        assert_eq!(p.rowmotion_order_ideal(&[0]), vec![0, 1]);
        assert_eq!(p.rowmotion_order_ideal(&[0, 1]), vec![0, 1, 2]);
        assert_eq!(p.rowmotion_order_ideal(&[0, 1, 2]), Vec::<usize>::new());

        assert_eq!(
            p.rowmotion_orbit(&[]),
            vec![vec![], vec![0], vec![0, 1], vec![0, 1, 2]]
        );
    }

    #[test]
    fn test_rowmotion_v_poset_orbits() {
        let p = Poset::new(3, &[(0, 2), (1, 2)]);
        assert_eq!(
            p.rowmotion_orbits(),
            vec![
                vec![vec![], vec![0, 1], vec![0, 1, 2]],
                vec![vec![0], vec![1]],
            ]
        );
    }

    #[test]
    fn test_order_ideals_empty_poset() {
        let p = Poset::new(0, &[]);
        assert_eq!(p.order_ideals(), vec![Vec::<usize>::new()]);
        assert_eq!(p.rowmotion_orbit(&[]), vec![Vec::<usize>::new()]);
        assert_eq!(p.rowmotion_orbits(), vec![vec![Vec::<usize>::new()]]);
    }

    // -- Chain polynomial tests --

    #[test]
    fn test_chain_chain_polynomial() {
        assert_eq!(Poset::chain(3).chain_polynomial(), vec![1, 3, 3, 1]);
    }

    #[test]
    fn test_antichain_chain_polynomial() {
        assert_eq!(Poset::antichain(3).chain_polynomial(), vec![1, 3]);
    }

    #[test]
    fn test_diamond_chain_polynomial() {
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(p.chain_polynomial(), vec![1, 4, 5, 2]);
    }

    #[test]
    fn test_fence_chain_polynomial_independent_of_labeling() {
        let p = Poset::fence(4);
        let q = p.natural_relabeling();
        assert_eq!(p.chain_polynomial(), q.chain_polynomial());
    }

    // -- Order-preserving map tests (Mathematica-verified) --

    #[test]
    fn test_chain_order_poly() {
        // Chain 0<1<2, k=3: C(3+2,3) = 10 weakly order-preserving maps
        let p = Poset::chain(3);
        assert_eq!(p.count_weak_order_preserving(3), 10);
        assert_eq!(p.count_weak_order_preserving(4), 20);
    }

    #[test]
    fn test_antichain_order_poly() {
        // Antichain on 3, k=2: 2^3 = 8
        let p = Poset::antichain(3);
        assert_eq!(p.count_weak_order_preserving(2), 8);
    }

    #[test]
    fn test_diamond_order_poly() {
        // Diamond: Ω(P,k) values from Mathematica: 1, 6, 20, 50, 105
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(p.count_weak_order_preserving(1), 1);
        assert_eq!(p.count_weak_order_preserving(2), 6);
        assert_eq!(p.count_weak_order_preserving(3), 20);
        assert_eq!(p.count_weak_order_preserving(4), 50);
        assert_eq!(p.count_weak_order_preserving(5), 105);
    }

    #[test]
    fn test_strict_order_poly() {
        // Chain 3 strict k=3: C(3,3) = 1
        let p = Poset::chain(3);
        assert_eq!(p.count_strict_order_preserving(3), 1);
        assert_eq!(p.count_strict_order_preserving(4), 4);

        // Diamond strict k=3: 1
        let d = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(d.count_strict_order_preserving(3), 1);
    }

    // -- P-Eulerian polynomial tests (Mathematica-verified) --

    #[test]
    fn test_chain_p_eulerian() {
        // Chain: one extension with 0 descents → [1]
        assert_eq!(Poset::chain(3).p_eulerian_polynomial(), vec![1]);
    }

    #[test]
    fn test_antichain_p_eulerian() {
        // Antichain 3 = all 6 permutations → Eulerian [1, 4, 1]
        assert_eq!(Poset::antichain(3).p_eulerian_polynomial(), vec![1, 4, 1]);
    }

    #[test]
    fn test_diamond_p_eulerian() {
        // Diamond → [1, 1]
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(p.p_eulerian_polynomial(), vec![1, 1]);
    }

    #[test]
    fn test_v_poset_p_eulerian() {
        // V-poset → [1, 1]
        let p = Poset::new(3, &[(0, 1), (0, 2)]);
        assert_eq!(p.p_eulerian_polynomial(), vec![1, 1]);
    }

    #[test]
    fn test_fence_p_eulerian() {
        // Fence 4 → [0, 4, 1] (Mathematica)
        let p = Poset::new(4, &[(0, 1), (2, 1), (2, 3)]);
        assert_eq!(p.p_eulerian_polynomial(), vec![0, 4, 1]);
    }

    #[test]
    fn test_n_poset_p_eulerian() {
        // N-poset → [1, 2]
        let p = Poset::new(4, &[(0, 1), (0, 2), (2, 3)]);
        assert_eq!(p.p_eulerian_polynomial(), vec![1, 2]);
    }

    // -- Constructor tests --

    #[test]
    fn test_fence_constructor() {
        let f = Poset::fence(4);
        // 0<1, 2<1, 2<3
        assert_eq!(f.num_elements(), 4);
        assert_eq!(f.covers().len(), 3);
        assert_eq!(f.num_linear_extensions(), 5);
    }

    #[test]
    fn test_zig_zag_from_word() {
        let f = Poset::zig_zag_from_word("RLR").unwrap();
        assert_eq!(f, Poset::fence(4));
        assert_eq!(f.p_eulerian_polynomial(), vec![0, 4, 1]);

        let g = Poset::zig_zag_from_word("LRL").unwrap();
        assert_eq!(g.covers(), &[(1, 0), (1, 2), (3, 2)]);
        assert_eq!(g.p_eulerian_polynomial(), vec![0, 1, 4]);

        assert!(Poset::zig_zag_from_word("RX").is_err());
    }

    #[test]
    fn test_generalized_snake_from_word() {
        let s = Poset::generalized_snake_from_word("LR").unwrap();
        assert_eq!(s.num_elements(), 6);
        assert!(s.is_naturally_labeled());
        assert_eq!(
            s.covers(),
            &[(0, 2), (1, 3), (2, 4), (3, 5), (2, 5), (1, 2),]
        );
    }

    #[test]
    fn test_generalized_snake_regular_words_are_delannoy_rows() {
        assert_eq!(
            Poset::generalized_snake_from_word("L")
                .unwrap()
                .p_eulerian_polynomial(),
            vec![1, 3, 1]
        );
        assert_eq!(
            Poset::generalized_snake_from_word("LR")
                .unwrap()
                .p_eulerian_polynomial(),
            vec![1, 5, 5, 1]
        );
        assert_eq!(
            Poset::generalized_snake_from_word("LRL")
                .unwrap()
                .p_eulerian_polynomial(),
            vec![1, 7, 13, 7, 1]
        );
        assert!(Poset::generalized_snake_from_word("LX").is_err());
    }

    #[test]
    fn test_from_shape() {
        // λ = (2,1): boxes (0,0), (0,1), (1,0)
        // Covers: (0,0)<(0,1) and (0,0)<(1,0)
        let p = Poset::from_shape(&Partition::new(vec![2, 1]));
        assert_eq!(p.num_elements(), 3);
        // Linear extensions: [0,1,2] and [0,2,1]
        assert_eq!(p.num_linear_extensions(), 2);
    }

    // -- Structural tests --

    #[test]
    fn test_minimal_maximal() {
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(p.minimal_elements(), vec![0]);
        assert_eq!(p.maximal_elements(), vec![3]);

        let a = Poset::antichain(3);
        assert_eq!(a.minimal_elements(), vec![0, 1, 2]);
        assert_eq!(a.maximal_elements(), vec![0, 1, 2]);
    }

    #[test]
    fn test_dual() {
        let p = Poset::chain(3);
        let d = p.dual();
        // Dual of 0<1<2 is 2<1<0
        assert_eq!(d.num_linear_extensions(), 1);
        let exts = d.linear_extensions();
        assert_eq!(exts[0], vec![2, 1, 0]);
    }

    #[test]
    fn test_naturally_labeled() {
        assert!(Poset::chain(3).is_naturally_labeled());
        // Fence has covers (2,1) which violates natural labeling
        assert!(!Poset::fence(4).is_naturally_labeled());
    }

    #[test]
    fn test_hasse_reduction() {
        // Add a transitive edge 0→2 to chain 0<1<2
        let p = Poset::new(3, &[(0, 1), (1, 2), (0, 2)]);
        let h = p.to_hasse_diagram();
        assert_eq!(h.covers().len(), 2); // 0→2 removed
    }

    #[test]
    fn test_empty_poset() {
        let p = Poset::new(0, &[]);
        assert_eq!(p.num_linear_extensions(), 1); // empty permutation
        assert_eq!(p.count_weak_order_preserving(5), 1);
    }

    // -- Natural relabeling tests --

    #[test]
    fn test_natural_relabeling_fence() {
        let f = Poset::fence(4); // covers (0,1),(2,1),(2,3) — not natural
        assert!(!f.is_naturally_labeled());
        let g = f.natural_relabeling();
        assert!(g.is_naturally_labeled());
        // Isomorphic: same number of linear extensions
        assert_eq!(g.num_linear_extensions(), f.num_linear_extensions());
    }

    #[test]
    fn test_natural_relabeling_already_natural() {
        let p = Poset::chain(4);
        assert!(p.is_naturally_labeled());
        let q = p.natural_relabeling();
        assert_eq!(p, q);
    }

    #[test]
    fn test_natural_relabeling_dual() {
        // Dual of chain 0<1<2<3 has covers (3,2),(2,1),(1,0) — all reversed
        let d = Poset::chain(4).dual();
        assert!(!d.is_naturally_labeled());
        let g = d.natural_relabeling();
        assert!(g.is_naturally_labeled());
        assert_eq!(g.num_linear_extensions(), 1);
    }

    // -- DP vs backtracking agreement tests --

    #[test]
    fn test_dp_vs_backtrack_chain() {
        let p = Poset::chain(5);
        for k in 0..=8 {
            assert_eq!(
                p.count_weak_order_preserving_dp(k),
                p.count_weak_order_preserving(k),
                "weak chain(5) k={}",
                k
            );
            assert_eq!(
                p.count_strict_order_preserving_dp(k),
                p.count_strict_order_preserving(k),
                "strict chain(5) k={}",
                k
            );
        }
    }

    #[test]
    fn test_dp_vs_backtrack_antichain() {
        let p = Poset::antichain(4);
        for k in 0..=6 {
            assert_eq!(
                p.count_weak_order_preserving_dp(k),
                p.count_weak_order_preserving(k),
                "weak antichain(4) k={}",
                k
            );
            assert_eq!(
                p.count_strict_order_preserving_dp(k),
                p.count_strict_order_preserving(k),
                "strict antichain(4) k={}",
                k
            );
        }
    }

    #[test]
    fn test_dp_vs_backtrack_diamond() {
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        for k in 0..=8 {
            assert_eq!(
                p.count_weak_order_preserving_dp(k),
                p.count_weak_order_preserving(k),
                "weak diamond k={}",
                k
            );
            assert_eq!(
                p.count_strict_order_preserving_dp(k),
                p.count_strict_order_preserving(k),
                "strict diamond k={}",
                k
            );
        }
    }

    #[test]
    fn test_dp_vs_backtrack_fence() {
        // Fence is NOT naturally labeled — the old backtracking silently
        // gives wrong results (skips parents with index > v). Compare the
        // DP (which auto-relabels) against the relabeled backtracking.
        let p = Poset::fence(5);
        assert!(!p.is_naturally_labeled());
        let q = p.natural_relabeling();
        assert!(q.is_naturally_labeled());
        for k in 0..=7 {
            assert_eq!(
                p.count_weak_order_preserving_dp(k),
                q.count_weak_order_preserving(k),
                "weak fence(5) k={}",
                k
            );
            assert_eq!(
                p.count_strict_order_preserving_dp(k),
                q.count_strict_order_preserving(k),
                "strict fence(5) k={}",
                k
            );
        }
    }

    #[test]
    fn test_dp_vs_backtrack_young_diagram() {
        // Shape (3,2,1) = 6 boxes
        let p = Poset::from_shape(&Partition::new(vec![3, 2, 1]));
        for k in 0..=8 {
            assert_eq!(
                p.count_weak_order_preserving_dp(k),
                p.count_weak_order_preserving(k),
                "weak (3,2,1) k={}",
                k
            );
            assert_eq!(
                p.count_strict_order_preserving_dp(k),
                p.count_strict_order_preserving(k),
                "strict (3,2,1) k={}",
                k
            );
        }
    }

    #[test]
    fn test_dp_large_shape_basic_bounds() {
        let p = Poset::from_shape(&Partition::new(vec![4, 3, 2, 1]));
        for k in 0..=7 {
            let weak = p.count_weak_order_preserving_dp(k);
            let strict = p.count_strict_order_preserving_dp(k);
            assert!(strict <= weak, "strict should be bounded by weak at k={k}");
            if k == 0 {
                assert_eq!(weak, 0);
                assert_eq!(strict, 0);
            }
        }
    }

    #[test]
    fn test_dp_bigint_matches_usize_small() {
        let p = Poset::from_shape(&Partition::new(vec![3, 2]));
        for k in 0..=6 {
            assert_eq!(
                p.count_weak_order_preserving_dp_bigint(k),
                BigInt::from(p.count_weak_order_preserving_dp(k))
            );
            assert_eq!(
                p.count_strict_order_preserving_dp_bigint(k),
                BigInt::from(p.count_strict_order_preserving_dp(k))
            );
        }
    }

    #[test]
    fn test_dp_bigint_handles_counts_past_i64() {
        let p = Poset::antichain(41);
        assert_eq!(
            p.count_weak_order_preserving_dp_bigint(3),
            BigInt::from(3u32).pow(41)
        );
    }

    // -- Ehrhart polynomial and h*-vector tests (Mathematica-verified) --
    //
    // Mathematica verification:
    //   Needs["Combinatorica`"];
    //   (* Chain(3): O(P) = {0 ≤ x1 ≤ x2 ≤ x3 ≤ 1} = standard simplex *)
    //   (* Ehr(t) = C(t+3,3) = (t+1)(t+2)(t+3)/6 *)
    //   (* Antichain(3): O(P) = [0,1]^3, Ehr(t) = (t+1)^3 *)

    fn rat(n: i64, d: i64) -> BigRat {
        BigRat::new(BigInt::from(n), BigInt::from(d))
    }

    #[test]
    fn test_ehrhart_chain3() {
        // Chain 0<1<2: O(P) is the 3-simplex {0 ≤ x1 ≤ x2 ≤ x3 ≤ 1}
        // Ehr(t) = C(t+3,3) = (t+1)(t+2)(t+3)/6 = t^3/6 + t^2 + 11t/6 + 1
        let p = Poset::chain(3);
        let ehr = p.order_polytope_ehrhart();
        assert_eq!(ehr.len(), 4); // degree 3
        assert_eq!(ehr[0], rat(1, 1)); // constant = 1
        assert_eq!(ehr[3], rat(1, 6)); // leading = 1/6
                                       // Verify at t=1: C(4,3)=4
        assert_eq!(eval_big_poly(&ehr, 1), rat(4, 1));
        // Verify at t=2: C(5,3)=10
        assert_eq!(eval_big_poly(&ehr, 2), rat(10, 1));
    }

    #[test]
    fn test_ehrhart_antichain3() {
        // Antichain(3): O(P) = [0,1]^3, Ehr(t) = (t+1)^3
        let p = Poset::antichain(3);
        let ehr = p.order_polytope_ehrhart();
        // (t+1)^3 = t^3 + 3t^2 + 3t + 1
        assert_eq!(ehr.len(), 4);
        assert_eq!(ehr[0], rat(1, 1));
        assert_eq!(ehr[1], rat(3, 1));
        assert_eq!(ehr[2], rat(3, 1));
        assert_eq!(ehr[3], rat(1, 1));
    }

    #[test]
    fn test_hstar_chain3() {
        // Chain(3): h* = [1] (simplex has h*=(1,0,0,...))
        // Actually h* = [1, 0, 0] but we trim trailing zeros → [1]
        let p = Poset::chain(3);
        assert_eq!(p.order_polytope_hstar(), vec![1]);
    }

    #[test]
    fn test_hstar_antichain3() {
        // Antichain(3): h* = Eulerian numbers A(3,k) = [1, 4, 1]
        let p = Poset::antichain(3);
        assert_eq!(p.order_polytope_hstar(), vec![1, 4, 1]);
    }

    #[test]
    fn test_hstar_diamond() {
        // Diamond: h* = P-Eulerian = [1, 1]
        let p = Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert_eq!(p.order_polytope_hstar(), vec![1, 1]);
    }

    #[test]
    fn test_hstar_equals_p_eulerian_naturally_labeled() {
        // Stanley's theorem: for naturally labeled posets, h* = P-Eulerian poly
        let posets = vec![
            Poset::chain(4),
            Poset::antichain(4),
            Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)]), // diamond
            Poset::new(4, &[(0, 1), (0, 2), (2, 3)]),         // N-poset
            Poset::from_shape(&Partition::new(vec![3, 2])),
            Poset::from_shape(&Partition::new(vec![2, 2, 1])),
        ];
        for p in posets {
            assert!(p.is_naturally_labeled());
            assert_eq!(
                p.order_polytope_hstar(),
                p.p_eulerian_polynomial(),
                "h* != P-Eulerian for {:?}",
                p
            );
        }
    }

    #[test]
    fn test_ehrhart_shape_22() {
        // λ = (2,2): this is the diamond poset.
        // Ω(P,k) for diamond at k=1..5: 1, 6, 20, 50, 105
        // Ehr(t) = Ω(P, t+1). Verify evaluations.
        let p = Poset::from_shape(&Partition::new(vec![2, 2]));
        let ehr = p.order_polytope_ehrhart();
        assert_eq!(eval_big_poly(&ehr, 0), rat(1, 1));
        assert_eq!(eval_big_poly(&ehr, 1), rat(6, 1));
        assert_eq!(eval_big_poly(&ehr, 2), rat(20, 1));
        assert_eq!(eval_big_poly(&ehr, 3), rat(50, 1));
    }

    #[test]
    fn test_ehrhart_fence10() {
        // fence(10): n=10, previously overflowed with i64 arithmetic.
        // Verify h* = P-Eulerian of the naturally relabeled poset.
        let p = Poset::fence(10);
        let hstar = p.order_polytope_hstar();
        let nat = p.natural_relabeling();
        let pe = nat.p_eulerian_polynomial();
        assert_eq!(hstar, pe);
    }

    #[test]
    fn test_ehrhart_matches_dp_counts_large_shape() {
        let p = Poset::from_shape(&Partition::new(vec![4, 3, 2, 1]));
        let ehr = p.order_polytope_ehrhart();
        for t in 0..=4 {
            assert_eq!(
                eval_big_poly(&ehr, t as i64),
                rat(p.count_weak_order_preserving_dp(t + 1) as i64, 1),
                "positive Ehrhart evaluation mismatch at t={t}"
            );
        }

        let sign = if p.num_elements().is_multiple_of(2) {
            1
        } else {
            -1
        };
        for k in 1..=4 {
            assert_eq!(
                eval_big_poly(&ehr, -(k as i64)),
                rat(
                    (sign * p.count_strict_order_preserving_dp(k - 1) as i64) as i64,
                    1
                ),
                "negative Ehrhart reciprocity mismatch at k={k}"
            );
        }
    }

    // -- Order-ideal DP for the P-Eulerian polynomial ----------------------

    fn big(values: &[i64]) -> Vec<BigInt> {
        values.iter().map(|&v| BigInt::from(v)).collect()
    }

    fn ideal_hstar(p: &Poset) -> Vec<BigInt> {
        p.p_eulerian_polynomial_ideal_dp(None)
            .expect("unbounded ideal DP")
    }

    /// Narayana numbers: the h*-vector of the order polytope of `2 x m`.
    fn narayana_row(m: usize) -> Vec<BigInt> {
        (0..m)
            .map(|k| binomial_big(m, k) * binomial_big(m, k + 1) / BigInt::from(m))
            .collect()
    }

    fn rectangle(rows: usize, cols: usize) -> Poset {
        Poset::from_shape(&Partition::new(vec![cols as u32; rows]))
    }

    #[test]
    fn test_ideal_dp_known_values() {
        assert_eq!(ideal_hstar(&Poset::new(0, &[])), big(&[1]));
        assert_eq!(ideal_hstar(&Poset::chain(1)), big(&[1]));
        assert_eq!(ideal_hstar(&Poset::chain(7)), big(&[1]));
        // Eulerian numbers A(4, k).
        assert_eq!(ideal_hstar(&Poset::antichain(4)), big(&[1, 11, 11, 1]));
        assert_eq!(ideal_hstar(&Poset::antichain(1)), big(&[1]));
        assert_eq!(ideal_hstar(&rectangle(2, 2)), big(&[1, 1]));
        assert_eq!(ideal_hstar(&rectangle(2, 3)), big(&[1, 3, 1]));
        assert_eq!(
            ideal_hstar(&Poset::new(4, &[(0, 1), (0, 2), (1, 3), (2, 3)])),
            big(&[1, 1])
        );
        for m in 1..=8 {
            assert_eq!(ideal_hstar(&rectangle(2, m)), narayana_row(m), "2 x {m}");
        }
    }

    #[test]
    fn test_ideal_dp_matches_frontier_on_standard_families() {
        let mut posets = vec![
            Poset::chain(5),
            Poset::antichain(6),
            Poset::fence(2),
            Poset::fence(7),
            Poset::fence(10),
            rectangle(3, 3),
            rectangle(3, 4),
            Poset::from_shape(&Partition::new(vec![4, 3, 2, 1])),
            Poset::from_shape(&Partition::new(vec![3, 3, 1])),
            Poset::new(6, &[(0, 1), (0, 2), (1, 3), (2, 3), (3, 4), (3, 5)]),
        ];
        // Product of two chains with a disjoint chain adjoined.
        posets.push(Poset::new(6, &[(0, 1), (2, 3), (3, 4), (4, 5)]));
        for p in posets {
            let frontier: Vec<BigInt> = p
                .order_polytope_hstar()
                .into_iter()
                .map(BigInt::from)
                .collect();
            assert_eq!(ideal_hstar(&p), frontier, "{p:?}");
        }
    }

    /// Deterministic random posets, including non-natural labelings.
    fn random_poset(seed: u64, n: usize) -> Poset {
        let mut state = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            state >> 33
        };
        let density = 1 + next() % 4;
        let mut covers = Vec::new();
        for a in 0..n {
            for b in a + 1..n {
                if next() % 8 < density {
                    covers.push((a, b));
                }
            }
        }
        // Fisher-Yates relabeling, so the labeling is usually not natural.
        let mut label: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            label.swap(i, (next() % (i as u64 + 1)) as usize);
        }
        let covers: Vec<_> = covers
            .into_iter()
            .map(|(a, b)| (label[a], label[b]))
            .collect();
        Poset::new(n, &covers)
    }

    #[test]
    fn test_ideal_dp_matches_frontier_on_random_posets() {
        let mut non_natural = 0;
        for seed in 0..120u64 {
            let n = 1 + (seed % 10) as usize;
            let p = random_poset(seed, n);
            if !p.is_naturally_labeled() {
                non_natural += 1;
            }
            let frontier: Vec<BigInt> = p
                .order_polytope_hstar()
                .into_iter()
                .map(BigInt::from)
                .collect();
            assert_eq!(ideal_hstar(&p), frontier, "seed {seed}: {p:?}");
        }
        assert!(non_natural > 30, "random sample must exercise relabeling");
    }

    #[test]
    fn test_ideal_dp_is_independent_of_the_labeling() {
        let natural = Poset::new(5, &[(0, 1), (0, 2), (1, 3), (2, 3), (3, 4)]);
        let reversed = Poset::new(5, &[(4, 3), (4, 2), (3, 1), (2, 1), (1, 0)]);
        assert!(!reversed.is_naturally_labeled());
        assert_eq!(ideal_hstar(&natural), ideal_hstar(&reversed));
    }

    #[test]
    fn test_ideal_dp_coefficient_and_key_widths_agree() {
        for seed in 0..40u64 {
            let n = 1 + (seed % 9) as usize;
            let p = random_poset(seed, n).natural_relabeling();
            let small = ideal_dp::<1, u128>(&p.parents, n, usize::MAX).expect("u128 DP");
            assert_eq!(
                small,
                ideal_dp::<1, BigInt>(&p.parents, n, usize::MAX).unwrap()
            );
            assert_eq!(
                small,
                ideal_dp::<2, u128>(&p.parents, n, usize::MAX).unwrap()
            );
            assert_eq!(
                small,
                ideal_dp::<16, BigInt>(&p.parents, n, usize::MAX).unwrap()
            );
        }
    }

    #[test]
    fn test_ideal_dp_handles_more_than_128_elements() {
        // 2 x 20 (n = 40, BigInt coefficients), 2 x 35 (two key words) and
        // 2 x 65 (n = 130, three key words): Narayana rows.
        for m in [20usize, 35, 65] {
            assert_eq!(ideal_hstar(&rectangle(2, m)), narayana_row(m), "2 x {m}");
        }
        // A chain on 200 elements needs four key words and has h* = 1.
        assert_eq!(ideal_hstar(&Poset::chain(200)), big(&[1]));
    }

    #[test]
    fn test_ideal_dp_state_limit_and_size_errors() {
        let p = Poset::antichain(12);
        assert_eq!(
            p.p_eulerian_polynomial_ideal_dp(Some(100)),
            Err(IdealDpError::StateLimitExceeded { max_states: 100 })
        );
        assert!(p.p_eulerian_polynomial_ideal_dp(Some(12 * 2048)).is_ok());
        // The limit counts stored rows: a chain on n elements needs exactly n.
        let chain = Poset::chain(9);
        assert!(chain.p_eulerian_polynomial_ideal_dp(Some(9)).is_ok());
        assert_eq!(
            chain.p_eulerian_polynomial_ideal_dp(Some(8)),
            Err(IdealDpError::StateLimitExceeded { max_states: 8 })
        );
        assert!(matches!(
            Poset::chain(IDEAL_DP_MAX_ELEMENTS + 1).p_eulerian_polynomial_ideal_dp(None),
            Err(IdealDpError::TooManyElements { .. })
        ));
    }
}
