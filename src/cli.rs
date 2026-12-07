//! CLI command definitions, input parsing, dispatch, and generated reference docs.

use crate::exact::{
    format_rational, parse_bigint_list, parse_rational, parse_rational_list,
    BinomialBasisPolynomial, EhrhartData, EhrhartPolynomial, HStarPolynomial,
};
use crate::families::{
    constraint_polytope_ehrhart, gt_constraint_polytope, gt_free_constraint_polytope,
    order_constraint_polytope, ConstraintOptions, ConstraintPolytopeInput,
};
use crate::families::{
    flow_ehrhart, gt_ehrhart, key_ehrhart, kostka_count, lr_count, order_ehrhart_with,
    parse_order_weight_polynomial, weighted_order_ehrhart_with, FlowInput, GtInput, KeyInput,
    KostkaInput, LrInput, OrderInput, OrderMethod, OrderOptions, OrderPolytopeMonomialWeight,
    OrderPolytopePolynomialWeight,
};
use crate::key_scan::{run_key_scan, KeyPacketMode, KeyScanInput};
use crate::render::{
    constraint_polynomiality_failed, constraint_warnings, parse_constraint_order_heuristic,
    render_constraint_polytope,
};
use crate::render::{
    render_count, render_ehrhart, render_ehrhart_with_method, render_polynomial,
    render_weighted_order_ehrhart, OutputFormat,
};
use clap::{Args, CommandFactory, Parser, Subcommand};
use num_rational::BigRational;
use serde_json::json;
use std::io::Read;
use std::path::PathBuf;

/// Exact Ehrhart computations and related combinatorial counting tools.
#[derive(Debug, Parser)]
#[command(
    name = "ehrcalc",
    version,
    about = "Exact Ehrhart computations and related combinatorial counts",
    long_about = "Ehrcalc computes Ehrhart polynomials, h*-vectors, dimensions, and related exact combinatorial data.\n\nEvery computational command uses exact arbitrary-size integers and rationals. The JSON format is the stable machine-readable contract; formula-producing commands also support LaTeX.",
    after_long_help = "Use `ehrcalc <command> --help` for exact input syntax and examples.\n\nFor generated Markdown command documentation, run `ehrcalc docs cli`."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Public command families and exact transform operations.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Compute exact Ehrhart data from bounds, differences, and subset sums.
    Polytope(PolytopeArgs),
    /// Compute Gelfand-Tsetlin Ehrhart, h*, and dimension data.
    Gt(GtArgs),
    /// Compute Kostka, skew Kostka, and flagged Kostka coefficients.
    Kostka(KostkaArgs),
    /// Compute a Littlewood-Richardson coefficient.
    Lr(LrArgs),
    /// Compute key-polynomial Ehrhart families from Kogan faces.
    Key(KeyArgs),
    /// Scan key h*-polynomials over full symmetric groups.
    KeyScan(KeyScanArgs),
    /// Compute order-polytope Ehrhart, h*, and dimension data.
    Order(OrderArgs),
    /// Compute acyclic flow-polytope Ehrhart, h*, and dimension data.
    Flow(FlowArgs),
    /// Interpolate an exact polynomial from distinct integral sample points.
    Interpolate(InterpolateArgs),
    /// Convert exact Ehrhart data to or from an h* numerator.
    Hstar(HstarArgs),
    /// Convert between the power basis and standard binomial basis.
    Binomial(BinomialArgs),
    /// Compute the finite difference of an exact polynomial.
    Delta(PolynomialArgs),
    /// Compute the discrete sum of an integer-valued polynomial.
    Sum(PolynomialArgs),
    /// Evaluate an exact polynomial at an integral argument.
    Eval(EvalArgs),
    /// Verify an exact polynomial against one independently supplied value.
    Verify(VerifyArgs),
    /// Render generated documentation from the command model.
    Docs {
        #[command(subcommand)]
        target: DocsTarget,
    },
}

impl Command {
    /// Return the stable CLI spelling for diagnostics and documentation.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Polytope(_) => "polytope",
            Self::Gt(_) => "gt",
            Self::Kostka(_) => "kostka",
            Self::Lr(_) => "lr",
            Self::Key(_) => "key",
            Self::KeyScan(_) => "key-scan",
            Self::Order(_) => "order",
            Self::Flow(_) => "flow",
            Self::Interpolate(_) => "interpolate",
            Self::Hstar(_) => "hstar",
            Self::Binomial(_) => "binomial",
            Self::Delta(_) => "delta",
            Self::Sum(_) => "sum",
            Self::Eval(_) => "eval",
            Self::Verify(_) => "verify",
            Self::Docs { .. } => "docs",
        }
    }
}

/// Output options shared by computational commands.
#[derive(Clone, Debug, Args)]
pub struct OutputArgs {
    /// Render as human-readable text, stable JSON, or LaTeX formulas.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
}

/// Arguments for a generic constraint-polytope calculation.
#[derive(Clone, Debug, Args)]
#[command(group(clap::ArgGroup::new("source").required(true).args(["input", "text", "stdin"])))]
pub struct PolytopeArgs {
    /// Read ehrcalc.constraint-polytope.v1 JSON from a file (`-` for stdin).
    #[arg(long)]
    input: Option<PathBuf>,
    /// Read the short constraint text syntax from a file (`-` for stdin).
    #[arg(long)]
    text: Option<PathBuf>,
    /// Read JSON from stdin.
    #[arg(value_parser = ["-"])]
    stdin: Option<String>,
    /// Use only nonnegative interpolation samples instead of reciprocity.
    #[arg(long)]
    positive_only: bool,
    /// Count at most 64 extra positive samples; warn when the polynomial fit misses.
    #[arg(long, default_value_t = 1)]
    extra_samples: usize,
    /// Comma-separated permutation of all original variable indices.
    #[arg(long, conflicts_with = "order_heuristic")]
    order: Option<String>,
    /// Ordering candidate; auto uses bounded frontier pilots (plan-only uses estimates).
    #[arg(long, default_value = "auto", value_parser = ["auto", "greedy", "sum-contiguous", "rcm", "exact-subset", "min-degree", "min-fill", "cm", "gt-level", "gt-row", "local"])]
    order_heuristic: String,
    /// Layer-state cap (default 1000000; GT/Kostka default to unlimited).
    #[arg(long, default_value_t = 1_000_000)]
    max_states: usize,
    /// Count with BigUint instead of certified modular reconstruction.
    #[arg(long)]
    exact: bool,
    /// Report affine dimension and estimated plans without counting samples.
    #[arg(long)]
    plan_only: bool,
    /// Exit with an error when extra samples or necessary polynomiality checks fail.
    #[arg(long)]
    fail_on_mismatch: bool,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for a GT Ehrhart calculation.
#[derive(Clone, Debug, Args)]
pub struct GtArgs {
    /// Outer partition, for example `4,3,1`.
    #[arg(long)]
    lambda: String,
    /// Optional inner partition for a skew shape.
    #[arg(long, default_value = "")]
    mu: String,
    /// Weight composition, for example `2,2,1`.
    #[arg(long)]
    weight: String,
    /// Per-label upper row flags.
    #[arg(long)]
    upper_flags: Option<String>,
    /// Per-label lower row flags.
    #[arg(long)]
    lower_flags: Option<String>,
    /// Abort the underlying DP if a level has more than this many states.
    #[arg(long)]
    max_states: Option<usize>,
    /// Use only nonnegative dilation samples instead of reciprocity.
    #[arg(long)]
    positive_only: bool,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for a direct Kostka count.
#[derive(Clone, Debug, Args)]
pub struct KostkaArgs {
    /// Outer partition, for example `4,3,1`.
    #[arg(long)]
    lambda: String,
    /// Optional inner partition for a skew shape.
    #[arg(long, default_value = "")]
    mu: String,
    /// Weight composition, for example `2,2,1`.
    #[arg(long)]
    weight: String,
    /// Per-label upper row flags.
    #[arg(long)]
    upper_flags: Option<String>,
    /// Per-label lower row flags.
    #[arg(long)]
    lower_flags: Option<String>,
    /// Abort the underlying DP if a level has more than this many states.
    #[arg(long)]
    max_states: Option<usize>,
    /// Print the full GT constraint JSON instead of counting.
    #[arg(long)]
    emit_constraints: bool,
    /// Emit only free entries, with frozen neighbours as marks.
    #[arg(long, requires = "emit_constraints")]
    reduced: bool,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for an LR coefficient.
#[derive(Clone, Debug, Args)]
pub struct LrArgs {
    /// Outer partition lambda.
    #[arg(long)]
    lambda: String,
    /// Inner partition mu.
    #[arg(long)]
    mu: String,
    /// Content partition nu.
    #[arg(long)]
    nu: String,
    /// Abort the underlying DP if a level has more than this many states.
    #[arg(long)]
    max_states: Option<usize>,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for a key-Ehrhart calculation.
#[derive(Clone, Debug, Args)]
pub struct KeyArgs {
    /// Dominant partition lambda.
    #[arg(long)]
    lambda: String,
    /// One-based permutation, for example `2,4,5,3,1`.
    #[arg(long)]
    sigma: String,
    /// A proven degree bound; the default is the full GT bound.
    #[arg(long)]
    max_degree: Option<usize>,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for a key scan over one or more symmetric groups.
#[derive(Clone, Debug, Args)]
#[command(after_long_help = "Examples:
  ehrcalc key-scan --n 3 --staircase --rows
  ehrcalc key-scan --n 5 --lambda 2,1,1 --sigma 4,2,5,1,3 --rows --format json
  ehrcalc key-scan --n 6 --staircase --checkpoint rows.jsonl")]
pub struct KeyScanArgs {
    /// Scan exactly this rank `S_n`.
    #[arg(long, conflicts_with = "max_n")]
    n: Option<usize>,
    /// Scan every rank from `S_1` through `S_max_n`.
    #[arg(long, conflicts_with = "n")]
    max_n: Option<usize>,
    /// Use the staircase partition `rho_n=(n-1,n-2,...,1,0)`.
    #[arg(long, conflicts_with_all = ["lambda", "gaps"])]
    staircase: bool,
    /// Dominant partition to scan, padded with trailing zeroes to rank `n`.
    #[arg(long, conflicts_with_all = ["staircase", "gaps"])]
    lambda: Option<String>,
    /// Adjacent gaps `lambda_i-lambda_{i+1}`, for example `2,1,1`.
    #[arg(long, conflicts_with_all = ["staircase", "lambda"])]
    gaps: Option<String>,
    /// Compute only this one-based permutation, for example `4,2,5,1,3`.
    #[arg(long)]
    sigma: Option<String>,
    /// Packet family to compute in addition to row data.
    #[arg(long, value_enum, default_value_t = KeyPacketMode::Auto)]
    packets: KeyPacketMode,
    /// Include every row in the final rendered output.
    #[arg(long)]
    rows: bool,
    /// Group available rows by the block-constant lambda contingency matrix.
    #[arg(long)]
    block_summary: bool,
    /// Compute only one lexicographic representative for each block matrix class.
    #[arg(long)]
    block_representatives: bool,
    /// First lexicographic permutation index to compute.
    #[arg(long, default_value_t = 0)]
    start_index: usize,
    /// Maximum number of new lexicographic rows to compute.
    #[arg(long)]
    limit: Option<usize>,
    /// Append each completed row as JSONL, so timeout-killed scans keep progress.
    #[arg(long)]
    checkpoint: Option<PathBuf>,
    /// Read previously checkpointed JSONL rows and skip them.
    #[arg(long)]
    resume: Option<PathBuf>,
    /// Read/write per-dilation JSONL samples for one selected `--sigma`.
    #[arg(long)]
    sample_checkpoint: Option<PathBuf>,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for an order-polytope calculation.
#[derive(Clone, Debug, Args)]
pub struct OrderArgs {
    /// Construct the chain on this many elements.
    #[arg(long, conflicts_with_all = ["antichain", "fence", "shape", "vertices", "covers"])]
    chain: Option<usize>,
    /// Construct the antichain on this many elements.
    #[arg(long, conflicts_with_all = ["chain", "fence", "shape", "vertices", "covers"])]
    antichain: Option<usize>,
    /// Construct the fence on this many elements.
    #[arg(long, conflicts_with_all = ["chain", "antichain", "shape", "vertices", "covers"])]
    fence: Option<usize>,
    /// Construct the Ferrers-poset order polytope of this partition shape.
    #[arg(long, conflicts_with_all = ["chain", "antichain", "fence", "vertices", "covers"])]
    shape: Option<String>,
    /// Number of vertices for an explicit cover-relation input.
    #[arg(long, requires = "covers")]
    vertices: Option<usize>,
    /// Comma-separated zero-based covers, for example `0<1,0<2,1<3,2<3`.
    #[arg(long, requires = "vertices")]
    covers: Option<String>,
    /// Algorithm for the h* numerator: `ideals` (Stanley's descent generating
    /// function by a DP over order ideals), `frontier` (order-preserving map
    /// counts, reciprocity, interpolation), or `auto` (ideals within the state
    /// budget, otherwise frontier). Weighted inputs currently use ideals for auto.
    #[arg(long, value_enum, default_value_t = OrderMethod::Auto)]
    method: OrderMethod,
    /// Abort the ideals method if it stores more than this many
    /// (order ideal, last element) rows. Defaults to 2000000; with
    /// unweighted `--method auto` an exceeded budget falls back to frontier.
    /// Weighted inputs charge one state per row and normalized monomial.
    #[arg(long)]
    max_states: Option<usize>,
    /// Integer polynomial, e.g. 'x0^2 - 4*x0*x2 + 3*x1'. Variables use the
    /// original zero-based labels (row-major for shapes, path order for fences).
    #[arg(long, allow_hyphen_values = true, conflicts_with_all = ["weight_exponents", "emit_constraints"])]
    weight_polynomial: Option<String>,
    /// Add a coefficient-one monomial with one comma-separated exponent per vertex. Repeat to sum.
    #[arg(long, conflicts_with = "emit_constraints")]
    weight_exponents: Vec<String>,
    /// Print unit bounds and cover differences as constraint JSON.
    #[arg(long)]
    emit_constraints: bool,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for an acyclic flow-polytope calculation.
#[derive(Clone, Debug, Args)]
pub struct FlowArgs {
    /// Number of zero-based graph vertices.
    #[arg(long)]
    vertices: usize,
    /// Comma-separated directed edges, for example `0->1,0->2,1->3,2->3`.
    #[arg(long)]
    edges: String,
    /// Comma-separated netflow vector whose entries sum to zero.
    #[arg(long)]
    netflow: String,
    /// Abort the underlying DP if it exceeds this many states.
    #[arg(long)]
    max_states: Option<usize>,
    /// Use only nonnegative dilation samples instead of reciprocity.
    #[arg(long)]
    positive_only: bool,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for exact interpolation.
#[derive(Clone, Debug, Args)]
pub struct InterpolateArgs {
    /// Declared affine dimension and interpolation degree bound.
    #[arg(long)]
    dimension: usize,
    /// Comma-separated `dilation:value` pairs, for example `0:1,1:3,2:7`.
    #[arg(long)]
    points: String,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for h* conversion.
#[derive(Clone, Debug, Args)]
pub struct HstarArgs {
    /// Declared affine dimension.
    #[arg(long)]
    dimension: usize,
    /// Power-basis coefficients in ascending degree order.
    #[arg(long, conflicts_with = "hstar", required_unless_present = "hstar")]
    coefficients: Option<String>,
    /// h* coefficients in ascending degree order, including trailing zeros.
    #[arg(
        long,
        conflicts_with = "coefficients",
        required_unless_present = "coefficients"
    )]
    hstar: Option<String>,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for a power/binomial-basis conversion.
#[derive(Clone, Debug, Args)]
pub struct BinomialArgs {
    /// Power-basis coefficients in ascending degree order.
    #[arg(
        long,
        conflicts_with = "binomial",
        required_unless_present = "binomial"
    )]
    coefficients: Option<String>,
    /// Standard binomial-basis coefficients for `sum b_j binom(n,j)`.
    #[arg(
        long,
        conflicts_with = "coefficients",
        required_unless_present = "coefficients"
    )]
    binomial: Option<String>,
    /// Declared dimension when converting from the power basis.
    #[arg(long)]
    dimension: Option<usize>,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for transforms of a supplied power-basis polynomial.
#[derive(Clone, Debug, Args)]
pub struct PolynomialArgs {
    /// Declared affine dimension.
    #[arg(long)]
    dimension: usize,
    /// Power-basis coefficients in ascending degree order.
    #[arg(long)]
    coefficients: String,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for exact evaluation.
#[derive(Clone, Debug, Args)]
pub struct EvalArgs {
    /// Declared affine dimension.
    #[arg(long)]
    dimension: usize,
    /// Power-basis coefficients in ascending degree order.
    #[arg(long)]
    coefficients: String,
    /// Integral dilation argument.
    #[arg(long)]
    at: i64,
    #[command(flatten)]
    output: OutputArgs,
}

/// Arguments for one independent exact evaluation check.
#[derive(Clone, Debug, Args)]
pub struct VerifyArgs {
    /// Declared affine dimension.
    #[arg(long)]
    dimension: usize,
    /// Power-basis coefficients in ascending degree order.
    #[arg(long)]
    coefficients: String,
    /// Check one `dilation:value` pair, for example `4:105`.
    #[arg(long)]
    point: String,
    #[command(flatten)]
    output: OutputArgs,
}

/// Targets that can be rendered from the command model.
#[derive(Debug, Subcommand)]
pub enum DocsTarget {
    /// Render the generated Markdown CLI reference to standard output.
    Cli(DocsCliArgs),
}

/// Arguments controlling generated CLI-reference output.
#[derive(Clone, Debug, Args)]
pub struct DocsCliArgs {
    /// Write the generated Markdown reference to this path instead of standard output.
    #[arg(long)]
    write: Option<PathBuf>,
}

/// Run a parsed command. `None` asks the binary to display top-level help.
pub fn run(cli: Cli) -> Result<Option<String>, String> {
    let Some(command) = cli.command else {
        return Ok(None);
    };
    let output = match command {
        Command::Polytope(args) => {
            let path = args.input.as_ref().or(args.text.as_ref());
            let mut source = String::new();
            if args.stdin.is_some() || path.is_some_and(|p| p.as_os_str() == "-") {
                std::io::stdin()
                    .read_to_string(&mut source)
                    .map_err(|e| format!("reading stdin: {e}"))?;
            } else {
                let path = path.ok_or("supply --input, --text, or -")?;
                source = std::fs::read_to_string(path)
                    .map_err(|e| format!("reading {}: {e}", path.display()))?;
            }
            let input = if args.text.is_some() {
                source.parse::<ConstraintPolytopeInput>()
            } else {
                ConstraintPolytopeInput::from_json(&source)
            }
            .map_err(|e| e.to_string())?;
            let result = constraint_polytope_ehrhart(
                &input,
                &ConstraintOptions {
                    positive_only: args.positive_only,
                    extra_samples: args.extra_samples,
                    order: args
                        .order
                        .as_deref()
                        .map(|s| {
                            if s.trim().is_empty() {
                                Ok(Vec::new())
                            } else {
                                parse_usize_list(s, "order")
                            }
                        })
                        .transpose()?,
                    order_heuristic: parse_constraint_order_heuristic(&args.order_heuristic)?,
                    max_states: Some(args.max_states),
                    exact: args.exact,
                    plan_only: args.plan_only,
                },
            )?;
            for warning in constraint_warnings(&result) {
                eprintln!("warning: {warning}");
            }
            if args.fail_on_mismatch && constraint_polynomiality_failed(&result) {
                return Err("constraint polynomiality checks failed (--fail-on-mismatch)".into());
            }
            render_constraint_polytope(&result, args.output.format)
        }
        Command::Gt(args) => {
            let weight = parse_u32_list(&args.weight, "weight")?;
            let upper_flags = parse_optional_u32_list(args.upper_flags.as_deref(), "upper flags")?;
            let lower_flags = parse_optional_u32_list(args.lower_flags.as_deref(), "lower flags")?;
            validate_flag_lengths(&weight, upper_flags.as_deref(), lower_flags.as_deref())?;
            let data = gt_ehrhart(&GtInput {
                lambda: parse_u32_list(&args.lambda, "lambda")?,
                mu: parse_optional_u32_list(Some(&args.mu), "mu")?.unwrap_or_default(),
                weight,
                upper_flags,
                lower_flags,
                max_states: args.max_states,
                use_reciprocity: !args.positive_only,
            })?;
            render_ehrhart(&data, args.output.format)
        }
        Command::Kostka(args) => {
            let weight = parse_u32_list(&args.weight, "weight")?;
            let upper_flags = parse_optional_u32_list(args.upper_flags.as_deref(), "upper flags")?;
            let lower_flags = parse_optional_u32_list(args.lower_flags.as_deref(), "lower flags")?;
            validate_flag_lengths(&weight, upper_flags.as_deref(), lower_flags.as_deref())?;
            if args.emit_constraints {
                let input = GtInput {
                    lambda: parse_u32_list(&args.lambda, "lambda")?,
                    mu: parse_optional_u32_list(Some(&args.mu), "mu")?.unwrap_or_default(),
                    weight,
                    upper_flags,
                    lower_flags,
                    max_states: args.max_states,
                    use_reciprocity: true,
                };
                let constraints = if args.reduced {
                    gt_free_constraint_polytope(&input)?
                } else {
                    gt_constraint_polytope(&input)?
                };
                return serde_json::to_string_pretty(&constraints)
                    .map(Some)
                    .map_err(|e| e.to_string());
            }
            let count = kostka_count(&KostkaInput {
                lambda: parse_u32_list(&args.lambda, "lambda")?,
                mu: parse_optional_u32_list(Some(&args.mu), "mu")?.unwrap_or_default(),
                weight,
                upper_flags,
                lower_flags,
                max_states: args.max_states,
            })?;
            render_count("kostka", &count, args.output.format)
        }
        Command::Lr(args) => {
            let count = lr_count(&LrInput {
                lambda: parse_u32_list(&args.lambda, "lambda")?,
                mu: parse_u32_list(&args.mu, "mu")?,
                nu: parse_u32_list(&args.nu, "nu")?,
                max_states: args.max_states,
            })?;
            render_count("littlewood_richardson", &count, args.output.format)
        }
        Command::Key(args) => {
            let data = key_ehrhart(&KeyInput {
                lambda: parse_u32_list(&args.lambda, "lambda")?,
                sigma: parse_usize_list(&args.sigma, "sigma")?,
                max_degree: args.max_degree,
            })?;
            render_ehrhart(&data, args.output.format)
        }
        Command::KeyScan(args) => run_key_scan(&KeyScanInput {
            n: args.n,
            max_n: args.max_n,
            staircase: args.staircase,
            lambda: parse_optional_u32_list(args.lambda.as_deref(), "lambda")?,
            gaps: parse_optional_u32_list(args.gaps.as_deref(), "gaps")?,
            sigma: args
                .sigma
                .as_deref()
                .map(|value| parse_usize_list(value, "sigma"))
                .transpose()?,
            packets: args.packets,
            include_rows: args.rows,
            include_block_summary: args.block_summary,
            block_representatives: args.block_representatives,
            start_index: args.start_index,
            limit: args.limit,
            checkpoint: args.checkpoint,
            resume: args.resume,
            sample_checkpoint: args.sample_checkpoint,
            format: args.output.format,
        })?,
        Command::Order(args) => {
            let input = parse_order_input(&args)?;
            if args.emit_constraints {
                return serde_json::to_string_pretty(&order_constraint_polytope(&input)?)
                    .map(Some)
                    .map_err(|e| e.to_string());
            }
            let options = OrderOptions {
                method: args.method,
                max_states: args.max_states,
            };
            if let Some(weight) = parse_order_weight(&args, &input)? {
                let computation = weighted_order_ehrhart_with(&input, &weight, &options)?;
                render_weighted_order_ehrhart(&computation, args.output.format)
            } else {
                let computation = order_ehrhart_with(&input, &options)?;
                render_ehrhart_with_method(
                    &computation.data,
                    computation.method.as_str(),
                    args.output.format,
                )
            }
        }
        Command::Flow(args) => {
            let data = flow_ehrhart(&FlowInput {
                vertices: args.vertices,
                edges: parse_edges(&args.edges)?,
                netflow: parse_i64_list(&args.netflow, "netflow")?,
                max_states: args.max_states,
                use_reciprocity: !args.positive_only,
            })?;
            render_ehrhart(&data, args.output.format)
        }
        Command::Interpolate(args) => {
            let polynomial =
                EhrhartPolynomial::interpolate(args.dimension, &parse_points(&args.points)?)?;
            render_polynomial(
                "interpolate",
                &polynomial,
                polynomial.to_binomial_basis().ok().as_ref(),
                args.output.format,
            )
        }
        Command::Hstar(args) => {
            let data = if let Some(coefficients) = args.coefficients {
                EhrhartData::new(EhrhartPolynomial::new(
                    args.dimension,
                    parse_rational_list(&coefficients)?,
                )?)?
            } else {
                let hstar = HStarPolynomial::new(
                    args.dimension,
                    parse_bigint_list(args.hstar.as_deref().expect("clap requires hstar"))?,
                )?;
                EhrhartData::new(hstar.to_ehrhart()?)?
            };
            render_ehrhart(&data, args.output.format)
        }
        Command::Binomial(args) => {
            let polynomial = if let Some(coefficients) = args.coefficients {
                let coefficients = parse_rational_list(&coefficients)?;
                let dimension = args
                    .dimension
                    .unwrap_or(coefficients.len().saturating_sub(1));
                EhrhartPolynomial::new(dimension, coefficients)?
            } else {
                BinomialBasisPolynomial::new(parse_bigint_list(
                    args.binomial.as_deref().expect("clap requires binomial"),
                )?)
                .to_polynomial()?
            };
            let basis = polynomial.to_binomial_basis()?;
            render_polynomial("Ehrhart", &polynomial, Some(&basis), args.output.format)
        }
        Command::Delta(args) => {
            let polynomial = parse_polynomial_args(&args)?;
            let result = polynomial.finite_difference()?;
            render_polynomial(
                "Delta",
                &result,
                result.to_binomial_basis().ok().as_ref(),
                args.output.format,
            )
        }
        Command::Sum(args) => {
            let polynomial = parse_polynomial_args(&args)?;
            let result = polynomial.discrete_sum()?;
            render_polynomial(
                "sum",
                &result,
                result.to_binomial_basis().ok().as_ref(),
                args.output.format,
            )
        }
        Command::Eval(args) => {
            let polynomial =
                EhrhartPolynomial::new(args.dimension, parse_rational_list(&args.coefficients)?)?;
            render_value(
                "value",
                args.at,
                &polynomial.evaluate(args.at),
                args.output.format,
            )
        }
        Command::Verify(args) => {
            let polynomial =
                EhrhartPolynomial::new(args.dimension, parse_rational_list(&args.coefficients)?)?;
            let (point, expected) = parse_one_point(&args.point)?;
            render_verification(
                point,
                &expected,
                &polynomial.evaluate(point),
                args.output.format,
            )
        }
        Command::Docs { target } => match target {
            DocsTarget::Cli(args) => {
                let reference = cli_reference_markdown();
                if let Some(path) = args.write {
                    std::fs::write(&path, reference)
                        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
                    format!("wrote {}\n", path.display())
                } else {
                    reference
                }
            }
        },
    };
    Ok(Some(output))
}

/// Render Markdown command documentation directly from the Clap model.
pub fn cli_reference_markdown() -> String {
    let command = Cli::command();
    let mut markdown = String::from(
        "<!-- This file is generated by `ehrcalc docs cli`. Do not edit it manually. -->\n\n",
    );
    markdown.push_str("# Ehrcalc CLI Reference\n\n");
    markdown.push_str(
        "This reference is generated from the `clap` command model. It is the source-of-truth command reference; the README provides the higher-level project overview.\n\n",
    );
    markdown.push_str("## Top-Level Usage\n\n```text\n");
    let mut root = command.clone();
    markdown.push_str(&trim_trailing_help_whitespace(
        &root.render_long_help().to_string(),
    ));
    markdown.push_str("\n```\n\n## Commands\n\n");

    for subcommand in command.get_subcommands() {
        let mut detailed = subcommand.clone();
        markdown.push_str(&format!("### `ehrcalc {}`\n\n", subcommand.get_name()));
        markdown.push_str("```text\n");
        markdown.push_str(&trim_trailing_help_whitespace(
            &detailed.render_long_help().to_string(),
        ));
        markdown.push_str("\n```\n\n");
    }
    markdown
}

fn trim_trailing_help_whitespace(text: &str) -> String {
    text.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_polynomial_args(args: &PolynomialArgs) -> Result<EhrhartPolynomial, String> {
    EhrhartPolynomial::new(args.dimension, parse_rational_list(&args.coefficients)?)
}

fn parse_order_weight(
    args: &OrderArgs,
    input: &OrderInput,
) -> Result<Option<OrderPolytopePolynomialWeight>, String> {
    if let Some(expression) = &args.weight_polynomial {
        return parse_order_weight_polynomial(expression).map(Some);
    }
    if args.weight_exponents.is_empty() {
        return Ok(None);
    }
    let elements = match input {
        OrderInput::Covers { vertices, .. } => *vertices,
        OrderInput::Chain { elements }
        | OrderInput::Antichain { elements }
        | OrderInput::Fence { elements } => *elements,
        OrderInput::Shape { lambda } => lambda.iter().map(|&part| part as usize).sum(),
    };
    let mut terms = Vec::new();
    for dense in &args.weight_exponents {
        let powers = parse_u32_list(dense, "weight exponent")?;
        if powers.len() != elements {
            return Err(format!(
                "expected {elements} weight exponents, got {}",
                powers.len()
            ));
        }
        terms.push(
            OrderPolytopeMonomialWeight::new(1.into(), powers.into_iter().enumerate().collect())
                .map_err(|error| error.to_string())?,
        );
    }
    OrderPolytopePolynomialWeight::new(terms)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn parse_order_input(args: &OrderArgs) -> Result<OrderInput, String> {
    match (&args.chain, &args.antichain, &args.fence, &args.shape, &args.vertices, &args.covers) {
        (Some(elements), None, None, None, None, None) => Ok(OrderInput::Chain { elements: *elements }),
        (None, Some(elements), None, None, None, None) => Ok(OrderInput::Antichain { elements: *elements }),
        (None, None, Some(elements), None, None, None) => Ok(OrderInput::Fence { elements: *elements }),
        (None, None, None, Some(shape), None, None) => Ok(OrderInput::Shape { lambda: parse_u32_list(shape, "shape")? }),
        (None, None, None, None, Some(vertices), Some(covers)) => Ok(OrderInput::Covers {
            vertices: *vertices,
            covers: parse_covers(covers, *vertices)?,
        }),
        _ => Err("select exactly one order-polytope constructor: --chain, --antichain, --fence, --shape, or --vertices with --covers".to_string()),
    }
}

fn parse_u32_list(text: &str, name: &str) -> Result<Vec<u32>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    text.split(',')
        .map(|item| {
            item.trim()
                .parse::<u32>()
                .map_err(|_| format!("invalid {name} entry `{}`", item.trim()))
        })
        .collect()
}

fn parse_optional_u32_list(text: Option<&str>, name: &str) -> Result<Option<Vec<u32>>, String> {
    text.filter(|value| !value.trim().is_empty())
        .map(|value| parse_u32_list(value, name))
        .transpose()
}

fn parse_usize_list(text: &str, name: &str) -> Result<Vec<usize>, String> {
    if text.trim().is_empty() {
        return Err(format!("{name} must not be empty"));
    }
    text.split(',')
        .map(|item| {
            item.trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid {name} entry `{}`", item.trim()))
        })
        .collect()
}

fn parse_i64_list(text: &str, name: &str) -> Result<Vec<i64>, String> {
    if text.trim().is_empty() {
        return Err(format!("{name} must not be empty"));
    }
    text.split(',')
        .map(|item| {
            item.trim()
                .parse::<i64>()
                .map_err(|_| format!("invalid {name} entry `{}`", item.trim()))
        })
        .collect()
}

fn parse_edges(text: &str) -> Result<Vec<(usize, usize)>, String> {
    if text.trim().is_empty() {
        return Err("edge list must not be empty".to_string());
    }
    text.split(',')
        .map(|edge| {
            let (tail, head) = edge
                .trim()
                .split_once("->")
                .ok_or_else(|| format!("invalid edge `{}`; use tail->head", edge.trim()))?;
            Ok((
                tail.trim()
                    .parse::<usize>()
                    .map_err(|_| format!("invalid edge tail `{}`", tail.trim()))?,
                head.trim()
                    .parse::<usize>()
                    .map_err(|_| format!("invalid edge head `{}`", head.trim()))?,
            ))
        })
        .collect()
}

fn parse_covers(text: &str, vertices: usize) -> Result<Vec<(usize, usize)>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    text.split(',')
        .map(|cover| {
            let (lower, upper) = cover
                .trim()
                .split_once('<')
                .ok_or_else(|| format!("invalid cover `{}`; use lower<upper", cover.trim()))?;
            let lower = lower
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid cover vertex `{}`", lower.trim()))?;
            let upper = upper
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid cover vertex `{}`", upper.trim()))?;
            if lower >= vertices || upper >= vertices || lower == upper {
                return Err(format!(
                    "cover {lower}<{upper} is outside the vertex set 0..{}",
                    vertices.saturating_sub(1)
                ));
            }
            Ok((lower, upper))
        })
        .collect()
}

fn parse_points(text: &str) -> Result<Vec<(i64, BigRational)>, String> {
    if text.trim().is_empty() {
        return Err("point list must not be empty".to_string());
    }
    text.split(',').map(parse_one_point).collect()
}

fn parse_one_point(text: &str) -> Result<(i64, BigRational), String> {
    let (point, value) = text
        .trim()
        .split_once(':')
        .ok_or_else(|| format!("invalid point `{}`; use dilation:value", text.trim()))?;
    Ok((
        point
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid dilation `{}`", point.trim()))?,
        parse_rational(value)?,
    ))
}

fn validate_flag_lengths(
    weight: &[u32],
    upper: Option<&[u32]>,
    lower: Option<&[u32]>,
) -> Result<(), String> {
    for (name, flags) in [("upper flags", upper), ("lower flags", lower)] {
        if let Some(flags) = flags {
            if flags.len() != weight.len() {
                return Err(format!(
                    "{name} has length {}, but weight has length {}",
                    flags.len(),
                    weight.len()
                ));
            }
        }
    }
    Ok(())
}

fn render_value(label: &str, point: i64, value: &BigRational, format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => format!("{label}({point}): {}\n", format_rational(value)),
        OutputFormat::Json => {
            serde_json::to_string_pretty(&json!({ "point": point, label: format_rational(value) }))
                .expect("JSON value")
        }
        OutputFormat::Latex => format!("{}({}) = {}\n", label, point, format_rational(value)),
    }
}

fn render_verification(
    point: i64,
    expected: &BigRational,
    actual: &BigRational,
    format: OutputFormat,
) -> String {
    let passed = expected == actual;
    match format {
        OutputFormat::Text => format!("point: {point}\nexpected: {}\nactual: {}\npassed: {passed}\n", format_rational(expected), format_rational(actual)),
        OutputFormat::Json => serde_json::to_string_pretty(&json!({ "point": point, "expected": format_rational(expected), "actual": format_rational(actual), "passed": passed })).expect("JSON verification"),
        OutputFormat::Latex => format!("P({point}) = {}\\quad\\text{{expected }}{}\\quad\\text{{passed: {passed}}}\n", format_rational(actual), format_rational(expected)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cover_and_edge_syntax() {
        assert_eq!(
            parse_covers("0<1,0<2", 3).expect("covers"),
            vec![(0, 1), (0, 2)]
        );
        assert_eq!(
            parse_edges("0->1,1->2").expect("edges"),
            vec![(0, 1), (1, 2)]
        );
        assert!(parse_covers("0<3", 3).is_err());
        assert!(parse_edges("0-1").is_err());
    }

    #[test]
    fn invokes_transform_and_family_commands() {
        let output = run(Cli {
            command: Some(Command::Interpolate(InterpolateArgs {
                dimension: 2,
                points: "0:1,1:3,2:7".to_string(),
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("interpolate command")
        .expect("output");
        assert!(output.contains("power_coefficients"));

        let output = run(Cli {
            command: Some(Command::Kostka(KostkaArgs {
                lambda: "2,1".to_string(),
                emit_constraints: false,
                reduced: false,
                mu: String::new(),
                weight: "1,1,1".to_string(),
                upper_flags: None,
                lower_flags: None,
                max_states: None,
                output: OutputArgs {
                    format: OutputFormat::Text,
                },
            })),
        })
        .expect("Kostka command")
        .expect("output");
        assert_eq!(output, "kostka: 2\n");
    }

    #[test]
    fn dispatches_all_primary_ehrhart_families() {
        let gt = run(Cli {
            command: Some(Command::Gt(GtArgs {
                lambda: "2,1".to_string(),
                mu: String::new(),
                weight: "1,1,1".to_string(),
                upper_flags: None,
                lower_flags: None,
                max_states: None,
                positive_only: false,
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("GT dispatch")
        .expect("GT output");
        assert!(gt.contains("ehrhart_power"));

        let lr = run(Cli {
            command: Some(Command::Lr(LrArgs {
                lambda: "2,1".to_string(),
                mu: "1".to_string(),
                nu: "2".to_string(),
                max_states: None,
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("LR dispatch")
        .expect("LR output");
        assert!(lr.contains("littlewood_richardson"));

        let key = run(Cli {
            command: Some(Command::Key(KeyArgs {
                lambda: "1".to_string(),
                sigma: "1".to_string(),
                max_degree: None,
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("key dispatch")
        .expect("key output");
        assert!(key.contains("hstar"));

        let key_scan = run(Cli {
            command: Some(Command::KeyScan(KeyScanArgs {
                n: Some(3),
                max_n: None,
                staircase: true,
                lambda: None,
                gaps: None,
                sigma: None,
                packets: KeyPacketMode::DRoute,
                rows: false,
                block_summary: false,
                block_representatives: false,
                start_index: 0,
                limit: None,
                checkpoint: None,
                resume: None,
                sample_checkpoint: None,
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("key-scan dispatch")
        .expect("key-scan output");
        assert!(key_scan.contains("route_summary"));
        assert!(key_scan.contains("d_cover_interlacing"));

        let order = run(Cli {
            command: Some(Command::Order(OrderArgs {
                weight_polynomial: None,
                weight_exponents: Vec::new(),
                emit_constraints: false,
                chain: None,
                antichain: None,
                fence: None,
                shape: None,
                vertices: Some(2),
                covers: Some("0<1".to_string()),
                method: OrderMethod::Auto,
                max_states: None,
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("order dispatch")
        .expect("order output");
        assert!(order.contains("dimension"));

        let flow = run(Cli {
            command: Some(Command::Flow(FlowArgs {
                vertices: 2,
                edges: "0->1,0->1".to_string(),
                netflow: "1,-1".to_string(),
                max_states: None,
                positive_only: false,
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("flow dispatch")
        .expect("flow output");
        assert!(flow.contains("hstar"));
    }

    #[test]
    fn transform_and_verification_dispatches_report_exact_data() {
        let hstar = run(Cli {
            command: Some(Command::Hstar(HstarArgs {
                dimension: 1,
                coefficients: None,
                hstar: Some("1,0".to_string()),
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("hstar dispatch")
        .expect("hstar output");
        assert!(hstar.contains("ehrhart_power"));

        let sum = run(Cli {
            command: Some(Command::Sum(PolynomialArgs {
                dimension: 1,
                coefficients: "1,1".to_string(),
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("sum dispatch")
        .expect("sum output");
        assert!(sum.contains("power_coefficients"));

        let verification = run(Cli {
            command: Some(Command::Verify(VerifyArgs {
                dimension: 1,
                coefficients: "1,1".to_string(),
                point: "3:4".to_string(),
                output: OutputArgs {
                    format: OutputFormat::Json,
                },
            })),
        })
        .expect("verification dispatch")
        .expect("verification output");
        assert!(verification.contains("\"passed\": true"));
    }

    #[test]
    fn invalid_flag_lengths_are_rejected_before_counting() {
        let error = run(Cli {
            command: Some(Command::Kostka(KostkaArgs {
                emit_constraints: false,
                reduced: false,
                lambda: "2,1".to_string(),
                mu: String::new(),
                weight: "1,1,1".to_string(),
                upper_flags: Some("1,2".to_string()),
                lower_flags: None,
                max_states: None,
                output: OutputArgs {
                    format: OutputFormat::Text,
                },
            })),
        })
        .expect_err("invalid flags must fail before calculation");
        assert!(error.contains("length"));
    }

    #[test]
    fn generated_reference_contains_detailed_help() {
        let reference = cli_reference_markdown();
        assert!(reference.contains("--upper-flags"));
        assert!(reference.contains("ehrcalc polytope"));
        assert!(reference.contains("--emit-constraints"));
        assert!(reference.contains("--extra-samples"));
        assert!(reference.contains("--order-heuristic"));
        assert!(reference.contains("--weight-polynomial"));
        assert!(reference.contains("--weight-exponents"));
        assert!(reference.contains("ehrcalc docs cli"));
        assert_eq!(reference, include_str!("../docs/cli.md"));
    }

    fn order_json(arguments: &[&str]) -> Result<serde_json::Value, String> {
        let mut argv = vec!["ehrcalc", "order", "--format", "json"];
        argv.extend_from_slice(arguments);
        let cli = Cli::try_parse_from(argv).map_err(|error| error.to_string())?;
        let output = run(cli)?.expect("order output");
        Ok(serde_json::from_str(&output).expect("order JSON"))
    }

    #[test]
    fn order_method_flag_selects_the_algorithm_and_reports_it() {
        let shape = ["--shape", "3,3,3"];
        let with = |extra: &[&str]| {
            let mut arguments = shape.to_vec();
            arguments.extend_from_slice(extra);
            order_json(&arguments).expect("order command")
        };
        let default = with(&[]);
        let auto = with(&["--method", "auto"]);
        let ideals = with(&["--method", "ideals"]);
        let frontier = with(&["--method", "frontier"]);
        assert_eq!(default["method"], "ideals");
        assert_eq!(auto, default);
        assert_eq!(ideals, default);
        assert_eq!(frontier["method"], "frontier");

        // Everything except the provenance field is identical.
        let strip = |mut value: serde_json::Value| {
            value.as_object_mut().unwrap().remove("method");
            value
        };
        assert_eq!(strip(ideals.clone()), strip(frontier));
        assert_eq!(ideals["dimension"], 9);
        assert_eq!(ideals["hstar"].as_array().unwrap().len(), 10);
        assert_eq!(ideals["hstar"][0], "1");
    }

    #[test]
    fn order_max_states_budget_errors_for_ideals_and_falls_back_for_auto() {
        let error = order_json(&[
            "--antichain",
            "10",
            "--method",
            "ideals",
            "--max-states",
            "50",
        ])
        .expect_err("budget exceeded");
        assert!(error.contains("exceeded the limit of 50"), "{error}");
        let auto = order_json(&["--antichain", "10", "--max-states", "50"]).expect("fallback");
        assert_eq!(auto["method"], "frontier");
        let roomy = order_json(&["--antichain", "10", "--max-states", "100000"]).expect("roomy");
        assert_eq!(roomy["method"], "ideals");
        assert_eq!(roomy["hstar"], auto["hstar"]);
        let error = order_json(&[
            "--antichain",
            "4",
            "--method",
            "frontier",
            "--max-states",
            "9",
        ])
        .expect_err("frontier has no budget");
        assert!(error.contains("max_states"), "{error}");
    }

    #[test]
    fn order_method_flag_rejects_unknown_values_and_keeps_text_output() {
        assert!(order_json(&["--chain", "3", "--method", "fast"]).is_err());
        let cli = Cli::try_parse_from(["ehrcalc", "order", "--chain", "2", "--format", "text"])
            .expect("parse");
        let text = run(cli).expect("text").expect("output");
        assert_eq!(
            text,
            "dimension: 2\nEhrhart(n): 1/2 n^2 + 3/2 n + 1\nhstar(t): [1, 0, 0]\nbinomial_basis: [1, 2, 1]\n"
        );
    }

    #[test]
    fn order_help_documents_the_default_state_budget() {
        let reference = cli_reference_markdown();
        assert!(reference.contains("--method <METHOD>"));
        assert!(reference.contains(&format!(
            "{}",
            crate::families::DEFAULT_ORDER_IDEAL_MAX_STATES
        )));
    }
}
