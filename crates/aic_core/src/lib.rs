//! Core library: ActivityInfo external calculations and the formula engine.
//!
//! - [`activityinfo`]: HTTP transport trait plus the native `reqwest` adapter.
//! - [`ExternalCalculationRunner`]: end-to-end pipeline for one database.
//! - [`formulas`]: expression language (parse, compile, evaluate against JSON records).

pub mod activityinfo;
pub mod external_calculations;
pub mod formulas;
pub mod utils;

pub use activityinfo::{ActivityInfoTransport, UpdateFormRecordsOutcome};
#[cfg(feature = "reqwest-client")]
pub use activityinfo::ReqwestTransport;
pub use external_calculations::{
    ExternalCalculationRunOptions, ExternalCalculationRunResult, ExternalCalculationRunner,
};
