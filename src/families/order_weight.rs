//! Parsing for integer polynomial weights in the original order-polytope labels.

use super::{OrderPolytopeMonomialWeight, OrderPolytopePolynomialWeight};
use crate::exact::ExactResult;
use num_bigint::BigInt;

/// Parse a sum or difference of monomials such as `x0^2 - 4*x0*x2 + 3*x1`.
/// Factors are decimal integers or zero-based variables with nonnegative powers.
/// The weight constructors collect repeated factors and like terms.
pub fn parse_order_weight_polynomial(
    expression: &str,
) -> ExactResult<OrderPolytopePolynomialWeight> {
    let mut rest = expression.trim();
    let mut terms = Vec::new();
    loop {
        let negative = rest.starts_with('-');
        if negative || rest.starts_with('+') {
            rest = rest[1..].trim_start();
        }
        let mut coefficient = BigInt::from(if negative { -1 } else { 1 });
        let mut powers = Vec::new();
        loop {
            if let Some(after_x) = rest.strip_prefix('x') {
                rest = after_x;
                let index = digits(&mut rest, "vertex index after x")?
                    .parse::<usize>()
                    .map_err(|_| "weight vertex index is too large")?;
                let power = if let Some(after_caret) = rest.strip_prefix('^') {
                    rest = after_caret.trim_start();
                    digits(&mut rest, "nonnegative integer exponent")?
                        .parse::<u32>()
                        .map_err(|_| "weight exponent is too large")?
                } else {
                    1
                };
                powers.push((index, power));
            } else {
                coefficient *= digits(&mut rest, "integer or variable")?
                    .parse::<BigInt>()
                    .map_err(|_| "invalid integer in weight")?;
            }
            if let Some(after_star) = rest.strip_prefix('*') {
                rest = after_star.trim_start();
            } else {
                break;
            }
        }
        terms.push(
            OrderPolytopeMonomialWeight::new(coefficient, powers)
                .map_err(|error| error.to_string())?,
        );
        if rest.is_empty() {
            break;
        }
        if !rest.starts_with(['+', '-']) {
            return Err(format!(
                "expected '+', '-' or '*' in weight before `{rest}`"
            ));
        }
    }
    OrderPolytopePolynomialWeight::new(terms).map_err(|error| error.to_string())
}

fn digits<'a>(rest: &mut &'a str, expected: &str) -> ExactResult<&'a str> {
    let len = rest.bytes().take_while(u8::is_ascii_digit).count();
    if len == 0 {
        return Err(format!("expected {expected} in weight at `{rest}`"));
    }
    let (digits, suffix) = rest.split_at(len);
    *rest = suffix.trim_start();
    Ok(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_collects_signed_order_weight_terms() {
        let weight = parse_order_weight_polynomial(" -2*x1*x1^2 + x0^0 + 5*x1^3 - 1 ").unwrap();
        assert_eq!(weight.monomials().len(), 1);
        assert_eq!(weight.monomials()[0].coefficient(), &BigInt::from(3));
        assert_eq!(weight.monomials()[0].exponents(), &[(1, 3)]);
        assert!(parse_order_weight_polynomial("x0-x0")
            .unwrap()
            .monomials()
            .is_empty());
        for invalid in [
            "", "+", "x", "2x0", "x0^", "x1^-2", "x0^1025", "x0*", "x 2", "x1 + -2", "x1/2", "1.5",
        ] {
            assert!(parse_order_weight_polynomial(invalid).is_err(), "{invalid}");
        }
    }
}
