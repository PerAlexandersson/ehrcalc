//! Exact GT, Kostka, LR, flow-polytope, and Ehrhart algorithms for Ehrcalc.
//!
//! The implementation was migrated from the legacy `kostka` project.  See
//! `../PROVENANCE.md` for migration scope and compatibility policy.

pub mod affine_hull;
pub mod constraint_polytope;
pub mod ehrhart;
pub mod flagged_formula;
pub mod flow;
pub mod gt_dim;
mod interior_shift;
pub mod kostka_dp;
mod kostka_factorization;
mod kostka_normalization;
pub mod lr;
pub mod packed_modular;
pub mod partition;
pub mod syt;
mod two_label;

pub use partition::Partition;
