# Output And MCP

## Result Model

Public commands and MCP tools return a shared result model.  A calculation
record includes:

- family name and normalized input;
- affine dimension;
- exact Ehrhart polynomial in ascending power-basis order;
- h* vector with its declared dimension;
- binomial-basis data when requested;
- sampled evaluations and verification outcomes; and
- family-specific diagnostics, such as GT flags or Bruhat cover packets.

JSON is the canonical external representation.  Integer and rational values
are strings in JSON when they may exceed safe JSON numeric precision.

### Order-polytope methods

The unweighted `order` family can compute h* in two exact ways, which return identical
results (same dimension, power coefficients, h* with its trailing zeros, and
binomial coordinates):

- `ideals`: Stanley's theorem, h*(O(P)) is the descent generating function of
  the linear extensions of a naturally labeled poset, computed by a dynamic
  program over order ideals keyed by (ideal, last element).  Its cost is the
  number of stored (ideal, last element) rows, so it suits long narrow posets
  and is exponential for wide ones (an antichain on `n` elements has `2^n`
  ideals).  It accepts posets with up to 1024 elements.
- `frontier`: counts (strict) order-preserving maps by a frontier dynamic
  program, uses Stanley-Macdonald reciprocity for negative dilations, and
  interpolates the Ehrhart polynomial.
- `auto` (default): `ideals` within the state budget, otherwise `frontier`.

`--max-states` (CLI) and `max_states` (MCP) bound the number of stored rows
of the ideals method; the default is 2,000,000 rows, which keeps one attempt
to well under a second and a few hundred megabytes.  An exceeded budget is an
error for `ideals`, a silent fallback for `auto`, and an invalid request for
`frontier`.  JSON results of the order family carry the additive string field
`method` with the method that actually ran (`ideals` or `frontier`, never
`auto`); text and LaTeX output are unchanged.

### Weighted order polytopes

For an integer polynomial `w`, the coefficient at dilation `k` in the
Ehrhart series is the sum of `w(x)` over lattice points in `k O(P)`.
Use `--weight-polynomial 'x0^2 - 4*x0*x2 + 3*x1'` for a signed sum of
monomials. Use explicit multiplication and nonnegative integer exponents.
Alternatively, each occurrence of `--weight-exponents` adds one monomial
of coefficient one, with one comma-separated exponent per vertex.
Both forms require a calculation and conflict with `--emit-constraints`.

The variable indices are the original zero-based vertex labels. A fence
uses path order (`0 < 1 > 2 < 3`); a partition shape numbers its cells
left to right in each row, starting with the longest row at the top.
The methods mean the same as without a weight: `ideals` reports a budget
error when the ideal DP exceeds `max_states` (default 2,000,000), `auto`
then falls back to `frontier`, and `frontier` ignores the order ideals.
Each stored (ideal, last vertex, normalized monomial) costs one state.

In JSON, `dimension` and `elements` give the affine dimension. The series
denominator is `(1-z)^(declared_degree+1)`, where `declared_degree` is
`elements + weight_degree`. The signed `hstar` array retains all
`declared_degree + 1` entries. The usual `ehrhart_power`, `polynomial_degree`,
`hstar_degree`, `binomial_basis` and `method` fields are also present.
The normalized `weight` array contains signed integer coefficient strings
and sparse `[vertex, exponent]` pairs with positive powers. Like terms are
collected. The zero weight is `[]` and has degree zero. The rational string
`weight_integral` gives the integral of the **full** polynomial over the
undilated order polytope, including every homogeneous component.

## Formats

Each public calculation supports:

- `text`: concise human-readable mathematical output;
- `json`: stable structured output for programs, fixtures, and MCP clients;
- `latex`: display-ready formulas using documented variable conventions.

Formatters must consume the same result object.  No formatter may recompute a
mathematical result.

## CLI

The CLI uses explicit family subcommands, such as `gt`, `key`, `order`, and
`flow`, plus transform-only commands such as `interpolate`, `hstar`, `delta`,
and `sum`.  Expensive scans must have bounded ranges and resumable JSONL
checkpoints.  Diagnostic options must identify the first failure
deterministically.

The `clap` command model is the source of truth for flags, command summaries,
and examples that belong in terminal help.  `ehrcalc --help` and
`ehrcalc <command> --help` are the primary command documentation.
`ehrcalc docs cli` renders `docs/cli.md` from that model.  A test compares the
rendered result with the checked-in file, so command help and the Markdown
reference cannot drift.  The README and architecture documents remain
handwritten because they explain workflows and mathematical design rather than
enumerating flags.

## MCP

`constraint_polytope_ehrhart` accepts an `input` constraint JSON object and
optional `positive_only`, `extra_samples` (default 1), `order` (array of
original indices), `order_heuristic`, `max_states` (default 1,000,000),
`exact`, and `plan_only`. It calls the same library service and result
renderer as `ehrcalc polytope`. The versioned
`ehrcalc.constraint-polytope-result.v1` response includes affine dimension,
implicit equalities, sample provenance, chosen orders, estimated and actual
peak states, per-component CRT bounds, Ehrhart/h*/binomial data, and warnings.
See [constraint polytopes](CONSTRAINT_POLYTOPES.md) for the complete contract
and the explicit polynomiality assumption.

The `ehrcalc-mcp` binary exposes structured library operations over stdio.
Its first tools are `ehrhart_transform` for exact conversion and transform
operations, and `compute_family` for GT, Kostka, LR, key, staircase
`key_scan`, order, and flow requests.  Each tool calls the same Ehrcalc
library adapter as the CLI.
The order requests (`order_covers`, `order_chain`, `order_antichain`,
`order_fence`, `order_shape`) accept the optional fields `method` (`auto`,
`ideals`, or `frontier`; default `auto`) and `max_states`, matching the CLI
flags `--method` and `--max-states`, and report the method used in the
response field `method`. On every order request, supply either a
`weight_polynomial` string or a `weight_monomials` array in the same format as
the returned `weight`. For example:

```json
{"family":"order_antichain","elements":3,"weight_monomials":[{"coefficient":"1","exponents":[[0,1],[1,2]]}]}
```

The `KeyScan` family request also exposes the block-constant scan controls
`block_summary` and `block_representatives`, matching the CLI flags.  It also
accepts `sigma` to compute one selected permutation through the fast
principal-specialization scanner; these partial scans omit global packet
summaries.  For one selected `sigma`, `sample_checkpoint` reads and appends
per-dilation sample records before interpolation, which allows hard rows to
be accumulated across timeout-limited runs.
See [`KEY_HSTAR.md`](KEY_HSTAR.md) for the mathematical convention and the
matching CLI workflows.

The MCP input schema uses strings for arbitrary-size integers and rationals
where a JSON number would be unsafe.  It rejects unknown fields and ambiguous
transform inputs.  The initial tool surface covers:

- exact transforms and parsing;
- one-instance calculations for each mature family;
- bounded family scans; and
- verification of supplied Ehrhart data.

MCP request schemas must reject ambiguous input forms.  The response data must
match the CLI JSON schema closely enough that fixtures can exercise both
surfaces.  Expensive tool calls need explicit limits and must report partial
results or resumable checkpoint locations rather than relying on terminal
progress output.
