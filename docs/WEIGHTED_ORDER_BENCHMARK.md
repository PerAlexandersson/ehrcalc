# Weighted order-polytope benchmark

The release example prints JSON Lines. Its `--list` mode records the covers,
weight terms, number of order ideals, exact linear-extension count and the
quantity `extension_subset_work = linear_extensions * 2^s`, with `s` the
maximum total degree of the weight. Large integers and h* coefficients are
decimal strings. The modeled quantity counts extension/subset pairs for one
degree-`s` monomial. It describes the degree dependence in Theorem 4.4.
Evaluating a polynomial term by term entails additional work. Section 5 gives
the Sage timings as plots. [Huang et al., Theorem 4.4 and Section 5](https://arxiv.org/abs/2611.40016)

- `paper` draws 30 posets of size 15 from seed `0x261140016005`. For each
  pair `i < j`, one fair-bit draw decides whether to add the relation. We
  reduce to covers and retain each poset with fewer than 100,000 extensions.
  The weights `w1` and `w2` use variables 0, 1 and 2 as in Section 5.
- `large` uses four rectangles and three fences. Both paper weights and a
  degree-four monomial on four distinct vertices are included. Rectangles
  use row-major labels. Fences use the vertex labels of the zigzag starting
  with `0 < 1 > 2`. Each catalog entry contains the precise weight factors.
- `small` includes 30 seeded posets on one to six elements, signed polynomial
  fixtures, a three-element antichain, and a chain labeled in reverse order.

Every poset also has the constant weight `one`. The unweighted ideal DP
computes its h* vector once per repetition. This gives one overhead measurement
per poset, shared by its weights. Its runner record contains the degree and
modeled work for every weight under `weight_models`. The brute method directly
sums the weight over weakly order-preserving maps into `0..=m` at every
`m = 0, ..., n+s`, then converts those values to a numerator of length
`n+s+1`. It accepts at most six elements. The `ideal` method runs
`Poset::weighted_order_polytope_hstar_ideal_dp`. The self-check compares it
with brute force on every small case (including signed weights), compares
weight one against the existing ideal DP and checks two explicit weighted
numerators.

Run the example with `--self-check` or `--list --suite large` via the project's
release build procedure. With the resulting executable, a Linux runner using
Python 3.11 or later can time the methods:

```sh
nice -n 15 python3 examples/run_weighted_order_benchmark.py \
  --binary "$CARGO_TARGET_DIR/release/examples/weighted_order_benchmark" \
  --suite small paper large --method ideal brute unweighted --output "$results"
```

Set `results` to a JSONL file in the benchmark output directory. The runner
launches one child at a time, with an 8 GiB address-space cap and a default
120-second wall limit across the three repetitions of a case. Each completed
record contains the three method times and their median in seconds. Method
times exclude startup, fixture construction and extension counting. The wall
limit includes these costs. Incomplete cases have a status and a null median.
Repeating a command resumes its output after checking binary and timing
settings. The runner checks agreement across repetitions and across methods on
each common (poset, weight), including results loaded on resume.

## Results (2026-12-07)

Medians of three release runs at nice 15 on the development machine, `ideal`
method. The last column is the paper's extension/subset count `|L(P)| 2^s`.

| Input | Weight | s | Time | `\|L(P)\| 2^s` |
|---|---|---:|---:|---:|
| 28 paper posets (median) | w1 | 2 | 0.045 ms | ≤ 1.3e5 |
| 28 paper posets (median) | w2 | 4 | 0.070 ms | ≤ 5.3e5 |
| rectangle 5×6 | w2 | 4 | 0.93 ms | 6.3e12 |
| rectangle 5×6 | degree-4 monomial | 4 | 0.25 ms | 6.3e12 |
| fence 20 | w2 | 4 | 97 ms | 5.9e15 |
| fence 24 | w2 | 4 | 0.92 s | 2.5e20 |
| fence 24 | degree-4 monomial | 4 | 0.17 s | 2.5e20 |

The cost grows with the number of order ideals, not with the number of linear
extensions, and roughly linearly in the number of monomials of the weight.
