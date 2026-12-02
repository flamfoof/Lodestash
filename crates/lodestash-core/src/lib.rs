//! Core library: catalog, asset operations, types.
//!
//! Data model spec: docs/DATA-MODEL.md
//! Search spec:     docs/IDENTIFICATION-AND-SEARCH.md

pub mod catalog;
pub mod error;
pub mod fusion;
pub mod query;
#[cfg(test)]
pub(crate) mod testkit;
pub mod types;
pub mod vector;
