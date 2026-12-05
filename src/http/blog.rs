use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;

use crate::blog::service::{
    AppearanceVariantResponse, BlogResponse, CreateBlogRequest, CreateVariantRequest,
    OriginsResponse, ReplaceAppearanceRequest, ReplaceOriginsRequest, ReplacePageSettingsRequest,
    UpdateBlogRequest,
};
use crate::error::Error;
use crate::http::AppState;
use crate::http::auth::{AuthedUser, AuthedWriter};
use crate::http::json_body::StrictJson;

pub async fn create(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    StrictJson(body): StrictJson<CreateBlogRequest>,
) -> Result<(StatusCode, Json<BlogResponse>), Error> {
    let created = state.blogs.create(user.id, &body).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn list(
    State(state): State<AppState>,
    session: AuthedUser,
) -> Result<Json<Vec<BlogResponse>>, Error> {
    Ok(Json(state.blogs.list_for_owner(session.user.id).await?))
}

pub async fn update(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    Path(blog_id): Path<String>,
    StrictJson(body): StrictJson<UpdateBlogRequest>,
) -> Result<Json<BlogResponse>, Error> {
    Ok(Json(state.blogs.update(user.id, &blog_id, &body).await?))
}

pub async fn delete(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    Path(blog_id): Path<String>,
) -> Result<StatusCode, Error> {
    // Blog and durable media-cleanup jobs commit in one transaction: a
    // crash can never delete the rows while the bucket cleanup metadata
    // disappears with them.
    let blog_uuid = crate::ids::parse_uuid_v7(&blog_id)?;
    state
        .media
        .delete_blog_with_cleanup(user.id, blog_uuid)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_appearance(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    Path(blog_id): Path<String>,
    StrictJson(body): StrictJson<ReplaceAppearanceRequest>,
) -> Result<Json<BlogResponse>, Error> {
    Ok(Json(
        state.blogs.set_appearance(user.id, &blog_id, &body).await?,
    ))
}

pub async fn set_pages(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    Path(blog_id): Path<String>,
    StrictJson(body): StrictJson<ReplacePageSettingsRequest>,
) -> Result<Json<BlogResponse>, Error> {
    Ok(Json(
        state
            .blogs
            .set_page_settings(user.id, &blog_id, &body)
            .await?,
    ))
}

pub async fn list_variants(
    State(state): State<AppState>,
    session: AuthedUser,
    Path(blog_id): Path<String>,
) -> Result<Json<Vec<AppearanceVariantResponse>>, Error> {
    Ok(Json(
        state.blogs.list_variants(session.user.id, &blog_id).await?,
    ))
}

pub async fn create_variant(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    Path(blog_id): Path<String>,
    StrictJson(body): StrictJson<CreateVariantRequest>,
) -> Result<(StatusCode, Json<AppearanceVariantResponse>), Error> {
    let created = state.blogs.create_variant(user.id, &blog_id, &body).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_variant(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    Path((blog_id, variant_id)): Path<(String, String)>,
) -> Result<StatusCode, Error> {
    state
        .blogs
        .delete_variant(user.id, &blog_id, &variant_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_origins(
    State(state): State<AppState>,
    AuthedWriter(user): AuthedWriter,
    Path(blog_id): Path<String>,
    StrictJson(body): StrictJson<ReplaceOriginsRequest>,
) -> Result<Json<OriginsResponse>, Error> {
    let origins = state.blogs.set_origins(user.id, &blog_id, &body).await?;
    Ok(Json(OriginsResponse { origins }))
}
