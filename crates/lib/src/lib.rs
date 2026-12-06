//! Client library for Turkish investment fund data from tefas.gov.tr.
//!
//! Start with [`TefasClient`] (async) or [`runtime::BlockingClient`]; every
//! fallible API returns [`Result`] with the crate's [`Error`].

// Library code returns errors instead of panicking (tests may unwrap).
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented
    )
)]
#![warn(missing_docs)]

// Compile the README examples as doctests so they stay correct.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub mod analysis;
pub mod api;
#[cfg(feature = "archive")]
pub mod archive;
/// Async [`TefasClient`] that runs TEFAS operations and returns typed results.
pub mod client;
pub mod config;
pub mod domain;
mod error;
/// Executors that run TEFAS operations in bulk (batches, threads, output files).
pub mod executors;
pub mod fundstatus;
pub mod http;
pub mod media;
/// HTML parsers for TEFAS pages (fund detail page).
pub mod parser;
pub mod portfolio;
pub mod report;
/// Blocking (synchronous) client wrapper around the async client.
pub mod runtime;
pub mod snapshot;
pub mod status;
/// High-level use cases that map user-facing requests to TEFAS operations.
pub mod usecase;

pub use crate::api::{Operation, OperationOld, normalize_fund_summary_list};
pub use crate::config::{
    AppConfig, AuthConfig, DEFAULT_USER_AGENT, HttpBackend, RetryConfig, TlsBackend, TlsConfig,
};
pub use crate::domain::QueryOperationName;
pub use crate::http::{NetworkClient, extract_hidden_fields, form_urlencode};
pub use crate::media::{ImageConvertStats, ImageOutputFormat, convert_getlogo_to_images};
pub use crate::parser::fund_page::parse_document;
pub use crate::parser::{FundPage, FundPageMeta, FundPageOutput, TefasPage};
pub use crate::usecase::{
    FetchBatchPlan, FetchBatchRequest, FundpageBatchPlan, FundpageBatchRequest, QueryBatchPlan,
    QueryBatchRequest, build_fetch_batch_plan, build_fundpage_batch_plan, build_query_batch_plan,
};
pub use client::{FundpageRunOptions, TefasClient};
pub use error::{Error, Result};
pub use executors::{
    FundpageJob, QueryJob, apply_set_overrides, run_fetch_batch, run_fundpage_batch,
    run_query_batch,
};
