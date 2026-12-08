# Ehrcalc 0.1.0

First stable release of the exact Ehrhart library, CLI and MCP server. All
workspace packages use version `0.1.0`. As with the release candidate, the
GitHub release supplies source archives only (build instructions below and in
README.md). Changes since 0.1.0-rc.1:

- Weighted order polytopes: the `order` CLI and all MCP order constructors
  accept polynomial weights on the original vertex labels and return exact
  power coefficients, signed h* with trailing zeros, and the integral of the
  full weight. The library entry point is `weighted_order_ehrhart_with`. The
  order-ideal route shares one numerator between monomials with equal
  exponents on the weighted vertices placed so far (identical output; 1.3–3.4x
  faster when the weight has several such monomials).

- GT Ehrhart polynomials of skew shapes and of flagged fibres count their
  relative interior by one weak flagged Kostka DP when every row allows an
  interval of letters with weakly increasing endpoints and a strictly feasible
  point exists (checked exactly with the certified affine hull): skew shapes
  with strictly decreasing outer and inner rows shift the outer rows by
  `2(r - i) + b_i`, the inner rows by `2(r - i) + a_i - 1` and the content by
  the number of rows allowing each letter; straight shapes with row maxima
  `b_i` subtract `r - i + 1` from the diagonal and one from every other
  allowed cell. Results are unchanged (exhaustive comparison with the strict
  DP on 8,694 two- and three-row skew and flagged inputs at three dilations);
  flagged staircases run 2.5x faster.
- Kostka level DP: existing states are found by their part slice without
  allocating a key, the ordinary (unflagged) DP keeps `u128` path counts and
  repeats with `BigUint` only when a count would exceed `u128`, and strip
  enumeration uses precomputed row capacities. Results, state counts and
  state-budget behavior are unchanged; degree-20 straight GT inputs run about
  1.3x faster (55 sampled cases with identical output).
- GT Ehrhart polynomials of primitive straight unflagged pairs (every proper
  dominance deficit positive, no explicit state budget) count their relative
  interior by an ordinary Kostka DP: at dilation `t` the interior count equals
  the Kostka number of the top row `t lambda - delta` (`delta` constant on each
  block of equal parts, `n + 1 - s - e` on the block `[s, e]`) and content
  `t w`, after a common determinant translation. Results are unchanged (an
  exhaustive test compares the strict DP on all such pairs with at most five
  rows and size at most eight, at three dilations); the adaptive reciprocity
  schedule is unchanged. Degree-20 straight inputs with 8–10 rows run 3–5x
  faster. Skew shapes, flags, nonprimitive pairs and state budgets keep the
  strict DP; the legacy path stays an independent implementation.
- Constraint audit fixes warn on fractional fixed marks/implicit equations and
  invalid fitted degree or leading coefficient even with zero extra samples.
  CLI/MCP requests cap variables at 256 and extra samples at 64, reject explicit
  order/heuristic conflicts, and offer `fail-on-mismatch`. Conflicting text
  bounds now represent an empty system. LR levels stream into capped maps,
  including the initial strip. Single-component samples/plans are reused,
  split estimates share one order, positive-only skips interior work, and auto
  subset DP stops at 16 variables (explicit 22). Strict pilots can add up to
  two bounded probes at later informative scales.

- Constraint-polytope auto ordering adds reverse minimum-degree/minimum-fill
  elimination, peripheral Cuthill–McKee variants, GT level/row sweeps and
  adjacent-swap improvement. Bounded dilation-one/two pilots select among
  candidates using actual frontier sizes; JSON records estimates, measurements,
  censoring and predictions. Explicit orders/heuristics bypass pilots and
  plan-only remains estimate-only. Auto subset minimax is limited to 16 free
  variables; explicit `exact-subset` retains its 22-variable limit. Counts and
  CRT certificates are unchanged. A portable JSONL benchmark adapter and
  Python 3.12 runner support bounded, resumable comparison batches.
- `ehrcalc order` computes h* by a dynamic program over order ideals
  (Stanley's descent generating function) when the poset has a moderate
  number of order ideals, and otherwise falls back to the previous frontier
  method.  The `6 x 6` rectangle drops from about a minute to a few milliseconds, and
  the `8 x 8` rectangle takes about 0.1 s.
  New options: `--method auto|ideals|frontier` and `--max-states`; matching
  optional MCP fields `method` and `max_states` on the order requests.
  JSON results gain the additive field `method`.  Results are identical for
  both methods.
- `HStarPolynomial::to_ehrhart` accumulates integer numerators and divides by
  `d!` once per coefficient, which speeds up large h* conversions.

# Ehrcalc 0.1.0-rc.1

First release candidate for the exact Ehrhart library, CLI and MCP server.
All workspace packages use version `0.1.0-rc.1`.

## Included

- Exact Ehrhart, h-star and binomial-basis transforms; GT/Kostka, flagged
  Kostka, LR counting, key, order and acyclic-flow families.
- Certified affine dimensions and relative-interior constraints for GT
  families, including degenerate and rational-only feasible directions.
- Wide arithmetic for flow validation/counting and LR/legacy Kostka size
  comparisons, with checked rejection at remaining fixed-width API limits.
- Correct key-face interiors and reciprocal counts including shared face
  intersections. The main key polynomial interpolation uses positive counts.
- Deterministic boundary regressions, independent exact-geometry checks,
  and debug/release CI.

## Build and check

```sh
cargo build --release --locked -p ehrcalc -p ehrcalc-mcp
cargo test --workspace --locked
cargo test --workspace --release --locked
```

This GitHub prerelease supplies source archives; no prebuilt binaries or
crates.io packages are published with it. Build with a current stable Rust
toolchain. See README.md for CLI/MCP usage and docs/BROAD_CORNER_FIXES.md for
the repaired cases and supported-size limits. Exhaustive Kogan enumeration
remains size-limited. Previously cached research results are not revalidated
merely by upgrading the implementation.
