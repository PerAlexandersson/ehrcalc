//! MCP tools backed directly by the Ehrcalc library.

use ehrcalc::exact::{
    format_rational, parse_bigint_list, parse_rational_list, BinomialBasisPolynomial, EhrhartData,
    EhrhartPolynomial, HStarPolynomial,
};
use ehrcalc::families::{constraint_polytope_ehrhart, ConstraintOptions, ConstraintPolytopeInput};
use ehrcalc::families::{
    flow_ehrhart, gt_ehrhart, key_ehrhart, kostka_count, lr_count, order_ehrhart_with,
    parse_order_weight_polynomial, weighted_order_ehrhart_with, FlowInput, GtInput, KeyInput,
    KostkaInput, LrInput, OrderInput, OrderMethod, OrderOptions, OrderPolytopeMonomialWeight,
    OrderPolytopePolynomialWeight,
};
use ehrcalc::key_scan::{run_key_scan, KeyPacketMode, KeyScanInput};
use ehrcalc::render::{
    constraint_polynomiality_failed, constraint_polytope_json, parse_constraint_order_heuristic,
};
use ehrcalc::render::{
    ehrhart_json, ehrhart_json_with_method, weighted_order_ehrhart_json, OutputFormat,
};
use num_rational::BigRational;
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{Implementation, ServerCapabilities, ServerInfo},
    tool, tool_handler, tool_router, ErrorData as McpError, Json, ServerHandler,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

/// MCP server for exact Ehrcalc operations.
#[derive(Debug, Clone)]
pub struct EhrcalcServer {
    tool_router: ToolRouter<Self>,
}

/// Generic bounds/differences/subset-sum request. `input` uses the exact
/// ehrcalc.constraint-polytope.v1 object (integer or rational-string endpoints).
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConstraintPolytopeRequest {
    /// Constraint object: at most 256 variables, optional names, bounds, differences and sums.
    #[schemars(with = "serde_json::Map<String, Value>")]
    pub input: Value,
    pub positive_only: Option<bool>,
    /// Default 1, maximum 64. Extra counts detect a failed polynomiality assumption.
    pub extra_samples: Option<usize>,
    /// Permutation of all original variable indices.
    pub order: Option<Vec<usize>>,
    /// auto (bounded pilots), greedy, sum-contiguous, rcm, exact-subset,
    /// min-degree, min-fill, cm, gt-level, gt-row, local.
    pub order_heuristic: Option<String>,
    /// Default 1000000, unlike unlimited GT/Kostka counters.
    pub max_states: Option<usize>,
    pub exact: Option<bool>,
    pub plan_only: Option<bool>,
    /// Return a tool error when extra samples or necessary polynomiality checks fail.
    pub fail_on_mismatch: Option<bool>,
}

/// Execute the same service and renderer used by `ehrcalc polytope`.
pub fn execute_constraint_polytope(request: &ConstraintPolytopeRequest) -> Result<Value, String> {
    if request.order.is_some() && request.order_heuristic.is_some() {
        return Err("order and order_heuristic are mutually exclusive".into());
    }
    if request
        .extra_samples
        .is_some_and(|n| n > ehrcalc::families::MAX_EXTRA_SAMPLES)
    {
        return Err(format!(
            "extra_samples must be at most {}",
            ehrcalc::families::MAX_EXTRA_SAMPLES
        ));
    }
    let input: ConstraintPolytopeInput =
        serde_json::from_value(request.input.clone()).map_err(|e| e.to_string())?;
    let options = ConstraintOptions {
        positive_only: request.positive_only.unwrap_or(false),
        extra_samples: request.extra_samples.unwrap_or(1),
        order: request.order.clone(),
        order_heuristic: parse_constraint_order_heuristic(
            request.order_heuristic.as_deref().unwrap_or("auto"),
        )?,
        max_states: Some(request.max_states.unwrap_or(1_000_000)),
        exact: request.exact.unwrap_or(false),
        plan_only: request.plan_only.unwrap_or(false),
    };
    let result = constraint_polytope_ehrhart(&input, &options)?;
    if request.fail_on_mismatch.unwrap_or(false) && constraint_polynomiality_failed(&result) {
        return Err("constraint polynomiality checks failed (fail_on_mismatch)".into());
    }
    Ok(constraint_polytope_json(&result))
}

/// Exact transform operation supported by `ehrhart_transform`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransformOperation {
    Interpolate,
    ToHstar,
    FromHstar,
    Binomial,
    Delta,
    Sum,
}

/// One exact interpolation sample.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SamplePoint {
    pub dilation: i64,
    /// Exact integer or rational value, for example `"17/3"`.
    pub value: String,
}

/// Input for exact polynomial transforms.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EhrhartTransformRequest {
    pub operation: TransformOperation,
    pub dimension: Option<usize>,
    /// Ascending power-basis coefficients, each an exact integer or rational string.
    pub coefficients: Option<Vec<String>>,
    /// h* or standard binomial coefficients, depending on `operation`.
    pub integer_coefficients: Option<Vec<String>>,
    pub points: Option<Vec<SamplePoint>>,
}

/// Tagged input for one supported family calculation.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "family", rename_all = "snake_case")]
pub enum FamilyRequest {
    Gt {
        lambda: Vec<u32>,
        mu: Option<Vec<u32>>,
        weight: Vec<u32>,
        upper_flags: Option<Vec<u32>>,
        lower_flags: Option<Vec<u32>>,
        max_states: Option<usize>,
        positive_only: Option<bool>,
    },
    Kostka {
        lambda: Vec<u32>,
        mu: Option<Vec<u32>>,
        weight: Vec<u32>,
        upper_flags: Option<Vec<u32>>,
        lower_flags: Option<Vec<u32>>,
        max_states: Option<usize>,
    },
    Lr {
        lambda: Vec<u32>,
        mu: Vec<u32>,
        nu: Vec<u32>,
        max_states: Option<usize>,
    },
    Key {
        lambda: Vec<u32>,
        sigma: Vec<usize>,
        max_degree: Option<usize>,
    },
    KeyScan {
        n: Option<usize>,
        max_n: Option<usize>,
        staircase: bool,
        lambda: Option<Vec<u32>>,
        gaps: Option<Vec<u32>>,
        sigma: Option<Vec<usize>>,
        packets: Option<KeyScanPacketRequest>,
        rows: Option<bool>,
        block_summary: Option<bool>,
        block_representatives: Option<bool>,
        start_index: Option<usize>,
        limit: Option<usize>,
        checkpoint: Option<String>,
        resume: Option<String>,
        sample_checkpoint: Option<String>,
    },
    OrderCovers {
        vertices: usize,
        covers: Vec<CoverInput>,
        method: Option<OrderMethodRequest>,
        max_states: Option<usize>,
        #[serde(flatten)]
        weight: OrderWeightRequest,
    },
    OrderChain {
        elements: usize,
        method: Option<OrderMethodRequest>,
        max_states: Option<usize>,
        #[serde(flatten)]
        weight: OrderWeightRequest,
    },
    OrderAntichain {
        elements: usize,
        method: Option<OrderMethodRequest>,
        max_states: Option<usize>,
        #[serde(flatten)]
        weight: OrderWeightRequest,
    },
    OrderFence {
        elements: usize,
        method: Option<OrderMethodRequest>,
        max_states: Option<usize>,
        #[serde(flatten)]
        weight: OrderWeightRequest,
    },
    OrderShape {
        lambda: Vec<u32>,
        method: Option<OrderMethodRequest>,
        max_states: Option<usize>,
        #[serde(flatten)]
        weight: OrderWeightRequest,
    },
    Flow {
        vertices: usize,
        edges: Vec<EdgeInput>,
        netflow: Vec<i64>,
        max_states: Option<usize>,
        positive_only: Option<bool>,
    },
}

/// Optional polynomial weight on the original zero-based poset labels.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct OrderWeightRequest {
    /// Signed polynomial such as `x0^2 - 4*x0*x2 + 3*x1`. Exclusive with `weight_monomials`.
    pub weight_polynomial: Option<String>,
    /// Sparse terms. An empty array denotes the zero weight.
    pub weight_monomials: Option<Vec<OrderWeightMonomialRequest>>,
}

/// One signed monomial on the original poset vertices.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrderWeightMonomialRequest {
    /// Signed decimal integer string.
    pub coefficient: String,
    /// Pairs of zero-based vertex index and nonnegative exponent.
    pub exponents: Vec<(usize, u32)>,
}

impl OrderWeightRequest {
    fn polynomial(&self) -> Result<Option<OrderPolytopePolynomialWeight>, String> {
        match (&self.weight_polynomial, &self.weight_monomials) {
            (None, None) => Ok(None),
            (Some(_), Some(_)) => {
                Err("weight_polynomial and weight_monomials are mutually exclusive".into())
            }
            (Some(expression), None) => parse_order_weight_polynomial(expression).map(Some),
            (None, Some(monomials)) => {
                let mut terms = Vec::with_capacity(monomials.len());
                for term in monomials {
                    let coefficient = term.coefficient.parse().map_err(|_| {
                        format!("invalid integer coefficient `{}`", term.coefficient)
                    })?;
                    terms.push(
                        OrderPolytopeMonomialWeight::new(coefficient, term.exponents.clone())
                            .map_err(|error| error.to_string())?,
                    );
                }
                OrderPolytopePolynomialWeight::new(terms)
                    .map(Some)
                    .map_err(|error| error.to_string())
            }
        }
    }
}

/// Packet summaries supported by the key scan.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeyScanPacketRequest {
    Auto,
    None,
    HChecks,
    DRoute,
}

/// Algorithm for the h* numerator of an order-polytope request.
///
/// `auto` (the default) tries the order-ideal method within its state budget
/// and otherwise uses the frontier method; `ideals` and `frontier` force one
/// method. `max_states` bounds the stored (order ideal, last element) rows of
/// the ideals method and is rejected with `frontier`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderMethodRequest {
    Auto,
    Ideals,
    Frontier,
}

fn order_options(method: &Option<OrderMethodRequest>, max_states: &Option<usize>) -> OrderOptions {
    OrderOptions {
        method: match method {
            None | Some(OrderMethodRequest::Auto) => OrderMethod::Auto,
            Some(OrderMethodRequest::Ideals) => OrderMethod::Ideals,
            Some(OrderMethodRequest::Frontier) => OrderMethod::Frontier,
        },
        max_states: *max_states,
    }
}

fn order_family_json(
    family: &str,
    input: &OrderInput,
    options: &OrderOptions,
    weight: &OrderWeightRequest,
) -> Result<Value, String> {
    let mut result = if let Some(weight) = weight.polynomial()? {
        weighted_order_ehrhart_json(&weighted_order_ehrhart_with(input, &weight, options)?)
    } else {
        let computation = order_ehrhart_with(input, options)?;
        ehrhart_json_with_method(&computation.data, computation.method.as_str())
    };
    result["family"] = json!(family);
    Ok(result)
}

/// One zero-based cover relation.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoverInput {
    pub lower: usize,
    pub upper: usize,
}

/// One zero-based directed flow edge.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeInput {
    pub tail: usize,
    pub head: usize,
}

#[tool_router(router = tool_router)]
impl EhrcalcServer {
    /// Construct a server with the registered exact tools.
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        output_schema = rmcp::handler::server::tool::schema_for_type::<serde_json::Map<String, Value>>(),
        description = "Exact Ehrhart data for rational constraints. input is an ehrcalc.constraint-polytope.v1 object: variables, bounds [[lower,upper]], differences [[i,j,c]] meaning x_i-x_j<=c, sums [{vars:[indices],lower,upper}]. Endpoints are integers or rational strings, null means absent. Assumes polynomiality; extra_samples defaults to 1 and mismatches appear in warnings. Returns ehrcalc.constraint-polytope-result.v1 with affine dimension, implicit equalities, sample counts, ordering plans, peak states, CRT evidence, polynomial/h*/binomial data. plan_only skips counting."
    )]
    pub fn constraint_polytope_ehrhart(
        &self,
        Parameters(request): Parameters<ConstraintPolytopeRequest>,
    ) -> Result<Json<Value>, McpError> {
        execute_constraint_polytope(&request)
            .map(Json)
            .map_err(invalid_params)
    }

    #[tool(
        output_schema = rmcp::handler::server::tool::schema_for_type::<serde_json::Map<String, Value>>(),
        description = "Run an exact Ehrhart transform: interpolate, convert to or from h*, convert binomial coordinates, take Delta, or take a discrete sum. Exact coefficients are strings."
    )]
    pub fn ehrhart_transform(
        &self,
        Parameters(request): Parameters<EhrhartTransformRequest>,
    ) -> Result<Json<Value>, McpError> {
        transform_json(&request).map(Json).map_err(invalid_params)
    }

    #[tool(
        output_schema = rmcp::handler::server::tool::schema_for_type::<serde_json::Map<String, Value>>(),
        description = "Compute exact data for one tagged family request: GT, Kostka, LR, key, order, or acyclic flow. Ehrhart responses include dimension, power coefficients, h*, and binomial coordinates. Order requests accept weight_polynomial or weight_monomials and return the exact weight integral."
    )]
    pub fn compute_family(
        &self,
        Parameters(request): Parameters<FamilyRequest>,
    ) -> Result<Json<Value>, McpError> {
        family_json(&request).map(Json).map_err(invalid_params)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for EhrcalcServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: Default::default(),
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "ehrcalc".to_string(),
                title: Some("Ehrcalc".to_string()),
                version: env!("CARGO_PKG_VERSION").to_string(),
                description: Some("Exact Ehrhart and combinatorial counting tools.".to_string()),
                icons: None,
                website_url: None,
            },
            instructions: Some(
                "Use exact string coefficients for large integers or rationals. Use compute_family for supported counting families and ehrhart_transform for family-neutral operations.".to_string(),
            ),
        }
    }
}

impl Default for EhrcalcServer {
    fn default() -> Self {
        Self::new()
    }
}

/// Execute an exact transform without an MCP transport. Used by tests and tools.
pub fn transform_json(request: &EhrhartTransformRequest) -> Result<Value, String> {
    let polynomial = match request.operation {
        TransformOperation::Interpolate => {
            let dimension = required_dimension(request)?;
            let points = request
                .points
                .as_ref()
                .ok_or_else(|| "interpolate requires points".to_string())?
                .iter()
                .map(|point| Ok((point.dilation, parse_exact(&point.value)?)))
                .collect::<Result<Vec<_>, String>>()?;
            EhrhartPolynomial::interpolate(dimension, &points)?
        }
        TransformOperation::FromHstar => {
            let dimension = required_dimension(request)?;
            let coefficients = request
                .integer_coefficients
                .as_ref()
                .ok_or_else(|| "from_hstar requires integer_coefficients".to_string())?;
            HStarPolynomial::new(dimension, parse_integer_strings(coefficients)?)?.to_ehrhart()?
        }
        TransformOperation::Binomial => {
            let coefficients = request
                .integer_coefficients
                .as_ref()
                .ok_or_else(|| "binomial requires integer_coefficients".to_string())?;
            BinomialBasisPolynomial::new(parse_integer_strings(coefficients)?).to_polynomial()?
        }
        TransformOperation::ToHstar | TransformOperation::Delta | TransformOperation::Sum => {
            let polynomial = polynomial_from_request(request)?;
            match request.operation {
                TransformOperation::ToHstar => polynomial,
                TransformOperation::Delta => polynomial.finite_difference()?,
                TransformOperation::Sum => polynomial.discrete_sum()?,
                _ => unreachable!("matched above"),
            }
        }
    };

    match request.operation {
        TransformOperation::ToHstar | TransformOperation::FromHstar => {
            let mut result = ehrhart_json(&EhrhartData::new(polynomial)?);
            result["operation"] = json!(operation_name(&request.operation));
            Ok(result)
        }
        _ => Ok(polynomial_json(
            &polynomial,
            operation_name(&request.operation),
        )),
    }
}

/// Execute one tagged family request without an MCP transport.
pub fn family_json(request: &FamilyRequest) -> Result<Value, String> {
    match request {
        FamilyRequest::Gt {
            lambda,
            mu,
            weight,
            upper_flags,
            lower_flags,
            max_states,
            positive_only,
        } => ehrhart_family_json(
            "gt",
            gt_ehrhart(&GtInput {
                lambda: lambda.clone(),
                mu: mu.clone().unwrap_or_default(),
                weight: weight.clone(),
                upper_flags: upper_flags.clone(),
                lower_flags: lower_flags.clone(),
                max_states: *max_states,
                use_reciprocity: !positive_only.unwrap_or(false),
            })?,
        ),
        FamilyRequest::Kostka {
            lambda,
            mu,
            weight,
            upper_flags,
            lower_flags,
            max_states,
        } => Ok(json!({
            "family": "kostka",
            "value": kostka_count(&KostkaInput {
                lambda: lambda.clone(),
                mu: mu.clone().unwrap_or_default(),
                weight: weight.clone(),
                upper_flags: upper_flags.clone(),
                lower_flags: lower_flags.clone(),
                max_states: *max_states,
            })?.to_string(),
        })),
        FamilyRequest::Lr {
            lambda,
            mu,
            nu,
            max_states,
        } => Ok(json!({
            "family": "lr",
            "value": lr_count(&LrInput {
                lambda: lambda.clone(),
                mu: mu.clone(),
                nu: nu.clone(),
                max_states: *max_states,
            })?.to_string(),
        })),
        FamilyRequest::Key {
            lambda,
            sigma,
            max_degree,
        } => ehrhart_family_json(
            "key",
            key_ehrhart(&KeyInput {
                lambda: lambda.clone(),
                sigma: sigma.clone(),
                max_degree: *max_degree,
            })?,
        ),
        FamilyRequest::KeyScan {
            n,
            max_n,
            staircase,
            lambda,
            gaps,
            sigma,
            packets,
            rows,
            block_summary,
            block_representatives,
            start_index,
            limit,
            checkpoint,
            resume,
            sample_checkpoint,
        } => {
            let output = run_key_scan(&KeyScanInput {
                n: *n,
                max_n: *max_n,
                staircase: *staircase,
                lambda: lambda.clone(),
                gaps: gaps.clone(),
                sigma: sigma.clone(),
                packets: packets
                    .map(key_scan_packet_mode)
                    .unwrap_or(KeyPacketMode::Auto),
                include_rows: rows.unwrap_or(false),
                include_block_summary: block_summary.unwrap_or(false),
                block_representatives: block_representatives.unwrap_or(false),
                start_index: start_index.unwrap_or(0),
                limit: *limit,
                checkpoint: checkpoint.as_ref().map(PathBuf::from),
                resume: resume.as_ref().map(PathBuf::from),
                sample_checkpoint: sample_checkpoint.as_ref().map(PathBuf::from),
                format: OutputFormat::Json,
            })?;
            serde_json::from_str(&output)
                .map_err(|error| format!("internal error: key scan JSON did not parse: {error}"))
        }
        FamilyRequest::OrderCovers {
            vertices,
            covers,
            method,
            max_states,
            weight,
        } => order_family_json(
            "order_covers",
            &OrderInput::Covers {
                vertices: *vertices,
                covers: covers
                    .iter()
                    .map(|cover| (cover.lower, cover.upper))
                    .collect(),
            },
            &order_options(method, max_states),
            weight,
        ),
        FamilyRequest::OrderChain {
            elements,
            method,
            max_states,
            weight,
        } => order_family_json(
            "order_chain",
            &OrderInput::Chain {
                elements: *elements,
            },
            &order_options(method, max_states),
            weight,
        ),
        FamilyRequest::OrderAntichain {
            elements,
            method,
            max_states,
            weight,
        } => order_family_json(
            "order_antichain",
            &OrderInput::Antichain {
                elements: *elements,
            },
            &order_options(method, max_states),
            weight,
        ),
        FamilyRequest::OrderFence {
            elements,
            method,
            max_states,
            weight,
        } => order_family_json(
            "order_fence",
            &OrderInput::Fence {
                elements: *elements,
            },
            &order_options(method, max_states),
            weight,
        ),
        FamilyRequest::OrderShape {
            lambda,
            method,
            max_states,
            weight,
        } => order_family_json(
            "order_shape",
            &OrderInput::Shape {
                lambda: lambda.clone(),
            },
            &order_options(method, max_states),
            weight,
        ),
        FamilyRequest::Flow {
            vertices,
            edges,
            netflow,
            max_states,
            positive_only,
        } => ehrhart_family_json(
            "flow",
            flow_ehrhart(&FlowInput {
                vertices: *vertices,
                edges: edges.iter().map(|edge| (edge.tail, edge.head)).collect(),
                netflow: netflow.clone(),
                max_states: *max_states,
                use_reciprocity: !positive_only.unwrap_or(false),
            })?,
        ),
    }
}

fn key_scan_packet_mode(mode: KeyScanPacketRequest) -> KeyPacketMode {
    match mode {
        KeyScanPacketRequest::Auto => KeyPacketMode::Auto,
        KeyScanPacketRequest::None => KeyPacketMode::None,
        KeyScanPacketRequest::HChecks => KeyPacketMode::HChecks,
        KeyScanPacketRequest::DRoute => KeyPacketMode::DRoute,
    }
}

fn required_dimension(request: &EhrhartTransformRequest) -> Result<usize, String> {
    request
        .dimension
        .ok_or_else(|| "operation requires a declared dimension".to_string())
}

fn polynomial_from_request(request: &EhrhartTransformRequest) -> Result<EhrhartPolynomial, String> {
    let dimension = required_dimension(request)?;
    let coefficients = request
        .coefficients
        .as_ref()
        .ok_or_else(|| "operation requires power-basis coefficients".to_string())?;
    EhrhartPolynomial::new(dimension, parse_rational_strings(coefficients)?)
}

fn parse_exact(text: &str) -> Result<BigRational, String> {
    parse_rational_list(text).and_then(|mut values| {
        if values.len() == 1 {
            Ok(values.remove(0))
        } else {
            Err(format!("expected one rational value, got `{text}`"))
        }
    })
}

fn parse_rational_strings(values: &[String]) -> Result<Vec<BigRational>, String> {
    values.iter().map(|value| parse_exact(value)).collect()
}

fn parse_integer_strings(values: &[String]) -> Result<Vec<num_bigint::BigInt>, String> {
    values
        .iter()
        .map(|value| {
            parse_bigint_list(value).and_then(|mut parsed| {
                if parsed.len() == 1 {
                    Ok(parsed.remove(0))
                } else {
                    Err(format!("expected one integer value, got `{value}`"))
                }
            })
        })
        .collect()
}

fn ehrhart_family_json(family: &str, data: EhrhartData) -> Result<Value, String> {
    let mut result = ehrhart_json(&data);
    result["family"] = json!(family);
    Ok(result)
}

fn polynomial_json(polynomial: &EhrhartPolynomial, operation: &str) -> Value {
    json!({
        "operation": operation,
        "dimension": polynomial.dimension(),
        "power_coefficients": polynomial.power_coeffs().iter().map(format_rational).collect::<Vec<_>>(),
        "binomial_coefficients": polynomial.to_binomial_basis().ok().map(|basis| basis.coeffs().iter().map(ToString::to_string).collect::<Vec<_>>()),
    })
}

fn operation_name(operation: &TransformOperation) -> &'static str {
    match operation {
        TransformOperation::Interpolate => "interpolate",
        TransformOperation::ToHstar => "to_hstar",
        TransformOperation::FromHstar => "from_hstar",
        TransformOperation::Binomial => "binomial",
        TransformOperation::Delta => "delta",
        TransformOperation::Sum => "sum",
    }
}

fn invalid_params(message: String) -> McpError {
    McpError::invalid_params(message, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_json_round_trips_hstar_data() {
        let output = transform_json(&EhrhartTransformRequest {
            operation: TransformOperation::ToHstar,
            dimension: Some(1),
            coefficients: Some(vec!["1".to_string(), "1".to_string()]),
            integer_coefficients: None,
            points: None,
        })
        .expect("h* transform");
        assert_eq!(output["hstar"], json!(["1", "0"]));
    }

    #[test]
    fn family_json_computes_kostka() {
        let output = family_json(&FamilyRequest::Kostka {
            lambda: vec![2, 1],
            mu: None,
            weight: vec![1, 1, 1],
            upper_flags: None,
            lower_flags: None,
            max_states: None,
        })
        .expect("Kostka MCP request");
        assert_eq!(output["value"], "2");
    }

    #[test]
    fn family_json_routes_order_and_flow_requests() {
        let order = family_json(&FamilyRequest::OrderChain {
            weight: OrderWeightRequest::default(),
            elements: 2,
            method: None,
            max_states: None,
        })
        .expect("order MCP request");
        assert_eq!(order["family"], "order_chain");
        assert_eq!(order["dimension"], 2);

        let flow = family_json(&FamilyRequest::Flow {
            vertices: 2,
            edges: vec![
                EdgeInput { tail: 0, head: 1 },
                EdgeInput { tail: 0, head: 1 },
            ],
            netflow: vec![1, -1],
            max_states: None,
            positive_only: Some(false),
        })
        .expect("flow MCP request");
        assert_eq!(flow["family"], "flow");
        assert_eq!(flow["hstar"], json!(["1", "0"]));
    }

    #[test]
    fn family_json_routes_key_scan_requests() {
        let output = family_json(&FamilyRequest::KeyScan {
            n: Some(3),
            max_n: None,
            staircase: true,
            lambda: None,
            gaps: None,
            sigma: None,
            packets: Some(KeyScanPacketRequest::DRoute),
            rows: Some(false),
            block_summary: None,
            block_representatives: None,
            start_index: Some(0),
            limit: None,
            checkpoint: None,
            resume: None,
            sample_checkpoint: None,
        })
        .expect("key scan MCP request");
        assert_eq!(output["family"], "key");
        assert_eq!(output["ranks"][0]["rows_total"], 6);
        assert_eq!(
            output["ranks"][0]["route_summary"]["d_cover_interlacing"]["pass"],
            8
        );
    }

    #[test]
    fn transform_json_rejects_ambiguous_or_missing_input() {
        let error = transform_json(&EhrhartTransformRequest {
            operation: TransformOperation::Interpolate,
            dimension: Some(1),
            coefficients: None,
            integer_coefficients: None,
            points: None,
        })
        .expect_err("interpolation without points must fail");
        assert!(error.contains("requires points"));
    }

    fn order_request(value: Value) -> Result<Value, String> {
        let request: FamilyRequest =
            serde_json::from_value(value).map_err(|error| error.to_string())?;
        family_json(&request)
    }

    #[test]
    fn order_requests_default_to_auto_and_report_the_method() {
        let auto = order_request(json!({"family": "order_shape", "lambda": [3, 3]}))
            .expect("default order request");
        assert_eq!(auto["family"], "order_shape");
        assert_eq!(auto["method"], "ideals");
        assert_eq!(auto["dimension"], 6);
        assert_eq!(auto["hstar"], json!(["1", "3", "1", "0", "0", "0", "0"]));

        let explicit =
            order_request(json!({"family": "order_shape", "lambda": [3, 3], "method": "auto"}))
                .unwrap();
        assert_eq!(explicit, auto);

        let frontier =
            order_request(json!({"family": "order_shape", "lambda": [3, 3], "method": "frontier"}))
                .unwrap();
        assert_eq!(frontier["method"], "frontier");
        let mut same = frontier.clone();
        same["method"] = json!("ideals");
        assert_eq!(same, auto);
    }

    #[test]
    fn order_requests_support_every_constructor_with_method_and_budget() {
        let requests = [
            json!({"family": "order_chain", "elements": 4}),
            json!({"family": "order_antichain", "elements": 5}),
            json!({"family": "order_fence", "elements": 6}),
            json!({"family": "order_shape", "lambda": [3, 2, 1]}),
            json!({"family": "order_covers", "vertices": 4,
                   "covers": [{"lower": 3, "upper": 2}, {"lower": 3, "upper": 1},
                              {"lower": 2, "upper": 0}, {"lower": 1, "upper": 0}]}),
        ];
        for request in requests {
            let mut ideals = request.clone();
            ideals["method"] = json!("ideals");
            ideals["max_states"] = json!(100_000);
            let mut frontier = request.clone();
            frontier["method"] = json!("frontier");
            let ideals = order_request(ideals).expect("ideals request");
            let frontier = order_request(frontier).expect("frontier request");
            assert_eq!(ideals["method"], "ideals");
            assert_eq!(frontier["method"], "frontier");
            for key in [
                "dimension",
                "hstar",
                "ehrhart_power",
                "binomial_basis",
                "family",
            ] {
                assert_eq!(ideals[key], frontier[key], "{request}: {key}");
            }
        }
    }

    #[test]
    fn order_request_budget_errors_for_ideals_and_falls_back_for_auto() {
        let error = order_request(json!({
            "family": "order_antichain", "elements": 8, "method": "ideals", "max_states": 10
        }))
        .expect_err("budget exceeded");
        assert!(error.contains("exceeded the limit of 10"), "{error}");
        let auto = order_request(json!({
            "family": "order_antichain", "elements": 8, "max_states": 10
        }))
        .expect("auto falls back");
        assert_eq!(auto["method"], "frontier");
        let error = order_request(json!({
            "family": "order_chain", "elements": 3, "method": "frontier", "max_states": 10
        }))
        .expect_err("frontier has no budget");
        assert!(error.contains("max_states"), "{error}");
    }

    #[test]
    fn order_requests_reject_unknown_methods() {
        assert!(
            order_request(json!({"family": "order_chain", "elements": 3, "method": "fast"}))
                .is_err()
        );
    }
}

#[cfg(test)]
mod constraint_audit_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_limits_conflicts_and_polynomiality_checks() {
        let fixed = json!({"variables":2,"bounds":[["1/2","1/2"],[0,1]]});
        let request = serde_json::from_value(json!({"input":fixed,"extra_samples":0})).unwrap();
        let result = execute_constraint_polytope(&request).unwrap();
        assert_eq!(result["polynomiality_checks_failed"], true);
        assert!(!result["warnings"].as_array().unwrap().is_empty());
        for (value, message) in [
            (
                json!({"input":{"variables":1000000000000_u64}}),
                "at most 256",
            ),
            (
                json!({"input":{"variables":0},"extra_samples":65}),
                "at most 64",
            ),
            (
                json!({"input":{"variables":1,"bounds":[[0,1]]},"order":[0],"order_heuristic":"auto"}),
                "mutually exclusive",
            ),
            (
                json!({"input":fixed,"extra_samples":0,"fail_on_mismatch":true}),
                "polynomiality checks failed",
            ),
            (
                json!({"input":{"variables":1,"bounds":[[0,"1/2"]]},"fail_on_mismatch":true}),
                "polynomiality checks failed",
            ),
        ] {
            let request = serde_json::from_value(value).unwrap();
            assert!(execute_constraint_polytope(&request)
                .unwrap_err()
                .contains(message));
        }
        let boundary = json!({"input":{"variables":256,"bounds":vec![vec![0,0];256]},"extra_samples":64,"plan_only":true});
        let request = serde_json::from_value(boundary).unwrap();
        assert!(execute_constraint_polytope(&request).is_ok());
    }
}
