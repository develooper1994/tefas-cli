//! IO-free domain types shared by the planning and execution layers.

use serde::{Deserialize, Serialize};

/// Name of a TEFAS API operation as given by the user (e.g. `fonBilgiGetir`),
/// before it is resolved to an [`crate::Operation`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct QueryOperationName(pub String);

impl QueryOperationName {
    /// Wraps an operation name.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The operation name.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

#[cfg(test)]
mod tests;
