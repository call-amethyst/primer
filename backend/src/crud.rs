//! Shared helpers for conventional, owner-scoped resources.

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Page {
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

const fn default_limit() -> i64 {
    50
}

/// Generate only the conventional HTTP endpoints. Validation hooks run
/// before persistence; database invariants still belong in the repository
/// or database. For multi-step atomic operations, use a custom handler.
#[allow(unused_macros)]
macro_rules! owned_crud_routes {
    (
        model: $model:ident,
        repository: $repository:ident,
        create: $create:ident,
        update: $update:ident,
        collection: $collection:literal,
        item: $item:literal,
        validate_create: $validate_create:path,
        validate_update: $validate_update:path $(,)?
    ) => {
        #[utoipa::path(
            get, path = $collection,
            params(("limit" = Option<i64>, Query, description = "Page parameter"), ("offset" = Option<i64>, Query, description = "Page parameter")),
            security(("bearer_auth" = [])),
            responses((status = 200, description = "Success", body = Vec<$model>), (status = 400, description = "Invalid request"), (status = 401, description = "Unauthorized"))
        )]
        async fn list(
            crate::auth::extractor::AuthenticatedUser(user): crate::auth::extractor::AuthenticatedUser,
            axum::extract::State(state): axum::extract::State<crate::AppState>,
            axum::extract::Query(page): axum::extract::Query<crate::crud::Page>,
        ) -> Result<axum::Json<Vec<$model>>, crate::error::Error> {
            let repo = $repository::new(state.pool);
            Ok(axum::Json(repo.list(user.id, page.limit, page.offset).await?))
        }

        #[utoipa::path(
            get, path = $item,
            params(("id" = uuid::Uuid, Path, description = "Resource ID")),
            security(("bearer_auth" = [])),
            responses((status = 200, description = "Success", body = $model), (status = 401, description = "Unauthorized"), (status = 404, description = "Not found"))
        )]
        async fn get(
            crate::auth::extractor::AuthenticatedUser(user): crate::auth::extractor::AuthenticatedUser,
            axum::extract::State(state): axum::extract::State<crate::AppState>,
            axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
        ) -> Result<axum::Json<$model>, crate::error::Error> {
            let repo = $repository::new(state.pool);
            Ok(axum::Json(repo.find(user.id, id).await?))
        }

        #[utoipa::path(
            post, path = $collection, request_body = $create,
            security(("bearer_auth" = [])),
            responses((status = 201, description = "Created", body = $model), (status = 400, description = "Invalid request"), (status = 401, description = "Unauthorized"))
        )]
        async fn create(
            crate::auth::extractor::AuthenticatedUser(user): crate::auth::extractor::AuthenticatedUser,
            axum::extract::State(state): axum::extract::State<crate::AppState>,
            axum::Json(input): axum::Json<$create>,
        ) -> Result<(axum::http::StatusCode, axum::Json<$model>), crate::error::Error> {
            $validate_create(&state, user.id, &input).await?;
            let repo = $repository::new(state.pool);
            Ok((axum::http::StatusCode::CREATED, axum::Json(repo.insert(user.id, input).await?)))
        }

        #[utoipa::path(
            patch, path = $item, request_body = $update,
            params(("id" = uuid::Uuid, Path, description = "Resource ID")),
            security(("bearer_auth" = [])),
            responses((status = 200, description = "Success", body = $model), (status = 400, description = "Invalid request"), (status = 401, description = "Unauthorized"), (status = 404, description = "Not found"))
        )]
        async fn update(
            crate::auth::extractor::AuthenticatedUser(user): crate::auth::extractor::AuthenticatedUser,
            axum::extract::State(state): axum::extract::State<crate::AppState>,
            axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
            axum::Json(input): axum::Json<$update>,
        ) -> Result<axum::Json<$model>, crate::error::Error> {
            $validate_update(&state, user.id, id, &input).await?;
            let repo = $repository::new(state.pool);
            Ok(axum::Json(repo.update(user.id, id, input).await?))
        }

        #[utoipa::path(
            delete, path = $item,
            params(("id" = uuid::Uuid, Path, description = "Resource ID")),
            security(("bearer_auth" = [])),
            responses((status = 204, description = "Deleted"), (status = 401, description = "Unauthorized"), (status = 404, description = "Not found"))
        )]
        async fn delete(
            crate::auth::extractor::AuthenticatedUser(user): crate::auth::extractor::AuthenticatedUser,
            axum::extract::State(state): axum::extract::State<crate::AppState>,
            axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
        ) -> Result<axum::http::StatusCode, crate::error::Error> {
            let repo = $repository::new(state.pool);
            repo.delete(user.id, id).await?;
            Ok(axum::http::StatusCode::NO_CONTENT)
        }
    };
}

#[allow(unused_imports)]
pub(crate) use owned_crud_routes;

impl Page {
    pub(crate) fn validate(&self) -> Result<(), crate::error::Error> {
        if (1..=100).contains(&self.limit) && self.offset >= 0 {
            Ok(())
        } else {
            Err(crate::error::Error::BadRequest)
        }
    }
}
