//! Pure integer economy rules for the transport simulation.
//!
//! Every function here is a pure rule: plain values in, plain values out, no
//! `World` access, no clock, no RNG. This is what lets the simulation driver
//! that pays a company and the AI that is deciding whether a route is worth
//! building call exactly the same code.
//!
//! Arithmetic is integer or fixed-point only. Ratios are permille or basis
//! points. Every coefficient lives in [`tuning`].

pub mod costs;
pub mod payment;
pub mod tuning;

pub use payment::{delivery_revenue, CargoPaymentParams};
