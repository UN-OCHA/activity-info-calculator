//! ActivityInfo HTTP abstraction (transport trait + native `reqwest` impl).
//!
//! The Cloudflare Worker crate adds its own `fetch` implementation of
//! [`ActivityInfoTransport`].

#[cfg(feature = "reqwest-client")]
mod reqwest;
mod transport;

#[cfg(feature = "reqwest-client")]
pub use reqwest::ReqwestTransport;
pub use transport::{ActivityInfoTransport, UpdateFormRecordsOutcome};
