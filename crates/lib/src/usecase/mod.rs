use crate::domain::QueryOperationName;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
/// Request to run a batch of TEFAS query operations.
pub struct QueryBatchRequest {
    /// Operations to execute.
    pub operations: Vec<QueryOperationName>,
    /// Caller-requested concurrency; `None` selects the default policy.
    pub requested_concurrency: Option<usize>,
}

impl QueryBatchRequest {
    /// Creates a request from the operations and an optional concurrency.
    pub fn new(operations: Vec<QueryOperationName>, requested_concurrency: Option<usize>) -> Self {
        Self {
            operations,
            requested_concurrency,
        }
    }

    /// Returns the concurrency to use: the requested value (at least 1), or 4 for 8 or more operations, otherwise 2.
    pub fn effective_concurrency(&self) -> usize {
        if let Some(value) = self.requested_concurrency {
            return value.max(1);
        }

        // Greenfield default policy:
        // - Small query sets: conservative parallelism (2)
        // - Wide query sets: stronger fan-out (4)
        if self.operations.len() >= 8 { 4 } else { 2 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
/// Execution plan for a query batch.
pub struct QueryBatchPlan {
    /// Operations to execute.
    pub operations: Vec<QueryOperationName>,
    /// Resolved concurrency (at least 1).
    pub concurrency: usize,
}

/// Builds a [`QueryBatchPlan`] by resolving the effective concurrency of `request`.
pub fn build_query_batch_plan(request: QueryBatchRequest) -> QueryBatchPlan {
    QueryBatchPlan {
        concurrency: request.effective_concurrency(),
        operations: request.operations,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
/// Request to fetch fund pages for a batch of fund codes.
pub struct FundpageBatchRequest {
    /// Fund codes to fetch.
    pub codes: Vec<String>,
    /// Caller-requested concurrency; `None` means 2.
    pub requested_concurrency: Option<usize>,
}

impl FundpageBatchRequest {
    /// Creates a request from fund codes and an optional concurrency.
    pub fn new(codes: Vec<String>, requested_concurrency: Option<usize>) -> Self {
        Self {
            codes,
            requested_concurrency,
        }
    }

    /// Returns the requested concurrency (default 2), clamped to at least 1.
    pub fn effective_concurrency(&self) -> usize {
        self.requested_concurrency.unwrap_or(2).max(1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
/// Execution plan for a fund page batch.
pub struct FundpageBatchPlan {
    /// Fund codes to fetch.
    pub codes: Vec<String>,
    /// Resolved concurrency (at least 1).
    pub concurrency: usize,
}

/// Builds a [`FundpageBatchPlan`] by resolving the effective concurrency of `request`.
pub fn build_fundpage_batch_plan(request: FundpageBatchRequest) -> FundpageBatchPlan {
    let concurrency = request.effective_concurrency();
    FundpageBatchPlan {
        codes: request.codes,
        concurrency,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
/// Request to fetch a batch of URLs.
pub struct FetchBatchRequest {
    /// URLs to fetch.
    pub urls: Vec<String>,
    /// Caller-requested concurrency; `None` falls back to the backend default.
    pub requested_concurrency: Option<usize>,
    /// Default concurrency of the backend, used when none is requested.
    pub backend_default_concurrency: usize,
}

impl FetchBatchRequest {
    /// Creates a request from URLs, an optional concurrency and the backend default.
    pub fn new(
        urls: Vec<String>,
        requested_concurrency: Option<usize>,
        backend_default_concurrency: usize,
    ) -> Self {
        Self {
            urls,
            requested_concurrency,
            backend_default_concurrency,
        }
    }

    /// Returns the requested concurrency or the backend default, clamped to at least 1.
    pub fn effective_concurrency(&self) -> usize {
        self.requested_concurrency
            .unwrap_or(self.backend_default_concurrency)
            .max(1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
/// Execution plan for a URL fetch batch.
pub struct FetchBatchPlan {
    /// URLs to fetch.
    pub urls: Vec<String>,
    /// Resolved concurrency (at least 1).
    pub concurrency: usize,
}

/// Builds a [`FetchBatchPlan`] by resolving the effective concurrency of `request`.
pub fn build_fetch_batch_plan(request: FetchBatchRequest) -> FetchBatchPlan {
    let concurrency = request.effective_concurrency();
    FetchBatchPlan {
        urls: request.urls,
        concurrency,
    }
}

#[cfg(test)]
mod tests;
