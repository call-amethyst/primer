use axum::Router;
use sqlx::PgPool;
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};
#[cfg(debug_assertions)]
use utoipa_swagger_ui::SwaggerUi;

use crate::{
    AppState,
    auth::{
        extractor::AuthenticatedUser,
        login::{__path_login, login},
        refresh::{__path_refresh, refresh},
        register::{__path_register, register},
        service::AuthService,
        sessions::SessionRepository,
    },
    openapi::ApiDoc,
    ranking::{self, rankings::RankingRepository},
    user::UserRepository,
};

pub(crate) fn app_state(pool: PgPool) -> AppState {
    let auth = AuthService::new(
        UserRepository::new(pool.clone()),
        SessionRepository::new(pool.clone()),
    );
    let rankings = RankingRepository::new(pool.clone());
    AppState {
        auth,
        rankings,
        pool,
    }
}

/// Construct the application independently of the listener, for tests and embedding.
pub fn build_app(pool: PgPool) -> Router {
    let app_state = app_state(pool);
    let auth = OpenApiRouter::new()
        .routes(routes!(login))
        .routes(routes!(register))
        .routes(routes!(refresh));

    let api = OpenApiRouter::new()
        .merge(crate::access::router())
        .merge(crate::attendance::router())
        .merge(crate::compositions::router())
        .merge(crate::ranking::global::router())
        .merge(crate::matches::router())
        .merge(ranking::get_router())
        .merge(crate::comments::router())
        .merge(crate::history::router())
        .routes(routes!(hello));

    let app = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .nest("/api/v1", api)
        .nest("/api/auth", auth);

    // Extract the Axum router and generated OpenAPI specification
    let (app, openapi) = app.split_for_parts();
    #[cfg(not(debug_assertions))]
    let _ = openapi;

    #[cfg(debug_assertions)]
    let app = app.merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", openapi));

    app.with_state(app_state)
}

#[utoipa::path(
    get,
    path = "/hello",
    tag = "General",
    responses(
        (status = 200, description = "Hello response", body = String)
    )
)]
async fn hello(AuthenticatedUser(user): AuthenticatedUser) -> String {
    format!("Hello {}!", user.name)
}
