//! # Transport simulation primitive types and IDs
//!
//! This crate provides the foundational types used across the transport simulation:
//! - Strongly-typed IDs for entities
//! - Numeric units with compile-time safety
//! - Primitive enums for domain concepts
//! - Error types

pub mod aviation;
pub mod bridge_tunnel;
pub mod capability;
pub mod enum_;
pub mod error;
pub mod id;
pub mod rail;
pub mod road;
pub mod service;
pub mod unit;

pub use aviation::*;
pub use bridge_tunnel::*;
pub use capability::*;
pub use enum_::*;
pub use error::*;
pub use id::*;
pub use rail::*;
pub use road::*;
pub use service::*;
pub use unit::*;
