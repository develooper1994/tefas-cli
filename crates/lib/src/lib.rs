pub mod analysis;
pub mod api;
#[cfg(feature = "archive")]
pub mod archive;
pub mod client;
pub mod config;
pub mod domain;
mod error;
pub mod executors;
pub mod fundstatus;
pub mod http;
pub mod media;
pub mod parser;
pub mod portfolio;
pub mod report;
pub mod runtime;
pub mod snapshot;
pub mod status;
pub mod usecase;

pub use crate::api::{Operation, OperationOld, normalize_fund_summary_list};
pub use crate::config::{
    AppConfig, AuthConfig, DEFAULT_USER_AGENT, HttpBackend, RetryConfig, TlsBackend, TlsConfig,
};
pub use crate::domain::{DomainError, FundIdentity, FundProfile, FundReturns, QueryOperationName};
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
