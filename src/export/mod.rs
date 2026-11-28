mod archive;
mod repo;
mod service;

pub(crate) use service::{ExportDownload, ExportKind, ExportService};

use crate::error::{Error, InternalError};

fn internal(err: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::Internal(InternalError::new(err))
}
