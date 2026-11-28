use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::Response;

use crate::error::Error;
use crate::export::{ExportDownload, ExportKind};

use super::auth::AuthedSession;
use super::{AppState, StrictJson};

pub(super) async fn posts(
    State(state): State<AppState>,
    AuthedSession(user): AuthedSession,
) -> Result<Response, Error> {
    let download = state.exports.build(user.id, ExportKind::Posts).await?;
    Ok(attachment(
        download,
        "attachment; filename=\"statesu-posts.zip\"",
    ))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AccountExportRequest {
    password: String,
}

pub(super) async fn account(
    State(state): State<AppState>,
    AuthedSession(user): AuthedSession,
    StrictJson(request): StrictJson<AccountExportRequest>,
) -> Result<Response, Error> {
    state
        .auth_service
        .require_current_password(&user, &request.password)
        .await?;
    let profile = state.auth_service.me(&user).await?;
    let kind = ExportKind::Account {
        profile,
        email_verified_at: user.email_verified_at,
    };
    let download = state.exports.build(user.id, kind).await?;
    Ok(attachment(
        download,
        "attachment; filename=\"statesu-account.zip\"",
    ))
}

fn attachment(download: ExportDownload, disposition: &'static str) -> Response {
    let size = download.size;
    let mut response = Response::new(Body::from_stream(download.into_stream()));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static(disposition),
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    response
}
