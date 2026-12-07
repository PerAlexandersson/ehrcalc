# Ehrcalc MCP Server

`ehrcalc-mcp` exposes the exact Ehrcalc library through MCP stdio transport.
It is intentionally a thin server: it parses structured requests, calls the
same functions used by the `ehrcalc` CLI, and returns the shared JSON result
model.

Run `ehrcalc-mcp --help` for local server usage.  MCP clients start it with no
arguments and communicate over standard input and output.

Initial tools:

- `ehrhart_transform`: exact interpolation, h* conversion, finite difference,
  discrete summation, and binomial conversion.
- `compute_family`: GT, Kostka, LR, key, order, and acyclic flow requests.
- `constraint_polytope_ehrhart`: rational bounds, differences, and subset sums,
  with exact affine dimension, ordering plans, counts, CRT evidence, and
  polynomiality warnings. Its `input` is an
  `ehrcalc.constraint-polytope.v1` object; see
  [the constraint guide](../docs/CONSTRAINT_POLYTOPES.md) for options and output.

The order requests of `compute_family` take optional `method` (`auto`,
`ideals`, `frontier`; default `auto`) and `max_states` fields and report the
method used in the response field `method`.

Each order request also accepts either a `weight_polynomial` expression such
as `"x0^2 - 4*x0*x2 + 3*x1"` or a `weight_monomials` array. The following
request sums `x0*x1^2` over each dilated cube and returns `weight_integral`
equal to `"1/6"`:

```json
{"family":"order_antichain","elements":3,"weight_monomials":[{"coefficient":"1","exponents":[[0,1],[1,2]]}]}
```

Weighted methods behave as unweighted ones. The response includes the
normalized weight, the declared degree, and the signed h* coefficients
including trailing zeros. See [the output contract](../docs/OUTPUT_AND_MCP.md#weighted-order-polytopes).

All arbitrary-size integer and rational inputs use strings in JSON.
