//! Shared error type for `alestia-tools` asset converters, compilers, and CLI commands.

use core::fmt;
use std::io;

use alestia_core::LoaderError;
use alestia_ephem::sampled::SampleError;
use alestia_model::ModelError;
use alestia_util::BinaryError;

/// Unified error returned by `alestia-tools` operations.
#[derive(Debug)]
pub enum ToolError {
    /// Filesystem or stream I/O failure.
    Io(io::Error),
    /// Invalid CLI flag, argument, or parameter range.
    InvalidArgument(String),
    /// Model parsing, validation, or serialization error.
    Model(ModelError),
    /// Trajectory parsing or serialization error.
    Sample(SampleError),
    /// Catalog loading or formatting error.
    Loader(LoaderError),
    /// Low-level binary codec error.
    Binary(BinaryError),
    /// Requested subcommand requires an optional Cargo feature that is disabled.
    FeatureDisabled(&'static str),
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::InvalidArgument(msg) => write!(f, "invalid argument: {msg}"),
            Self::Model(err) => write!(f, "model error: {err}"),
            Self::Sample(err) => write!(f, "trajectory sample error: {err}"),
            Self::Loader(err) => write!(f, "catalog loader error: {err}"),
            Self::Binary(err) => write!(f, "binary codec error: {err}"),
            Self::FeatureDisabled(feature) => {
                write!(f, "operation requires building with `--features {feature}`")
            }
        }
    }
}

impl std::error::Error for ToolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Model(err) => Some(err),
            Self::Sample(err) => Some(err),
            Self::Loader(err) => Some(err),
            Self::Binary(err) => Some(err),
            Self::InvalidArgument(_) | Self::FeatureDisabled(_) => None,
        }
    }
}

impl From<io::Error> for ToolError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<ModelError> for ToolError {
    fn from(value: ModelError) -> Self {
        Self::Model(value)
    }
}

impl From<SampleError> for ToolError {
    fn from(value: SampleError) -> Self {
        Self::Sample(value)
    }
}

impl From<LoaderError> for ToolError {
    fn from(value: LoaderError) -> Self {
        Self::Loader(value)
    }
}

impl From<BinaryError> for ToolError {
    fn from(value: BinaryError) -> Self {
        Self::Binary(value)
    }
}
