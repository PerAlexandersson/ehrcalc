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
`n+s+1`. It accepts at most six elements. The self-check compares weight one
against the existing ideal DP and checks two explicit weighted numerators.

Run the example with `--self-check` or `--list --suite large` via the project's
release build procedure. With the resulting executable, a Linux runner using
Python 3.11 or later can time both reference methods:

```sh
nice -n 15 python3 examples/run_weighted_order_benchmark.py \
  --binary "$CARGO_TARGET_DIR/release/examples/weighted_order_benchmark" \
  --suite small paper large --method brute unweighted --output "$results"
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
