use axum::{Json, extract::State, response::IntoResponse};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{AppState, error::Error};
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub(crate) struct LoginRequest {
    riot_name: String,

    #[schema(format = Password)]
    password: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct LoginResponse {
    pub session_id: Uuid,

    pub user_id: Uuid,

    pub created_at: DateTime<Utc>,

    pub refreshed_at: DateTime<Utc>,

    pub expires_at: DateTime<Utc>,

    pub access_expires_at: DateTime<Utc>,

    #[schema(
        example = "Qm7Kx2pN9vRt5YwH3cDf8LzA1sUe6GjB4oMi0XqTnPk",
        content_encoding = "^[A-Za-z0-9_-]{43}$"
    )]
    pub access_token: String,

    #[schema(
        example = "Zp4Vn8Hs2LqR6xJt0BcW5mYk9DaF3uGe7Ni1XoTrQwM",
        content_encoding = "^[A-Za-z0-9_-]{43}$"
    )]
    pub refresh_token: String,
}

#[utoipa::path(
    post,
    path = "/login",
    tag = "Authentication",
    summary = "Log in",
    description = "Authenticates a user with their user id and password. Creates a session and returns access and refresh tokens.",
    request_body = LoginRequest,
    responses(
        (
            status = 200,
            description = "Login successful",
            body = LoginResponse
        ),
        (
            status = 400,
            description = "Invalid request body"
        ),
        (
            status = 401,
            description = "Invalid credentials"
        ),
        (
            status = 500,
            description = "Internal server error"
        )
    )
)]
pub(crate) async fn login(
    State(app_state): State<AppState>,
    Json(request): Json<LoginRequest>,
) -> Result<impl IntoResponse, Error> {
    let issued = app_state
        .auth
        .login(&request.riot_name, request.password)
        .await?;
    let session = issued.session;
    let tokens = issued.tokens;

    // Prepare response
    let response = LoginResponse {
        session_id: session.id,
        user_id: issued.user_id,

        created_at: session.created_at,
        refreshed_at: session.refreshed_at,
        expires_at: session.expires_at,
        access_expires_at: session.access_expires_at,

        access_token: tokens.access.base_64(),
        refresh_token: tokens.refresh.base_64(),
    };
    Ok(Json(response))
}
