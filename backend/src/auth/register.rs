use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{AppState, error::Error};

#[derive(Deserialize, ToSchema)]
pub(crate) struct RegisterRequest {
    #[schema(format = Password)]
    invitation: String,
    name: String,
    riot_name: String,

    #[schema(format = Password)]
    password: String,
}

#[utoipa::path(
    post,
    path = "/register",
    tag = "Authentication",
    summary = "Register",
    description = "Redeems a single-use invitation and creates an account.",
    request_body = RegisterRequest,
    responses(
        (
            status = 204,
            description = "Registration successful",
        ),
        (
            status = 400,
            description = "Invalid request body"
        ),
        (
            status = 403,
            description = "Invalid or expired invitation"
        ),
        (
            status = 409,
            description = "Duplicate uuid or riot name"
        ),
        (
            status = 500,
            description = "Internal server error"
        )
    )
)]
pub(crate) async fn register(
    State(app_state): State<AppState>,
    Json(request): Json<RegisterRequest>,
) -> Result<impl IntoResponse, Error> {
    app_state
        .auth
        .register(
            &request.name,
            &request.riot_name,
            request.password,
            &request.invitation,
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
