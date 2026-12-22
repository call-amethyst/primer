//! Opt-in reference resource for the generated CRUD infrastructure.

use chrono::{DateTime, Utc};
use primer_macros::OwnedCrud;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{AppState, crud::owned_crud_routes, error::Error};

#[derive(Debug, Serialize, ToSchema, OwnedCrud)]
#[crud(table = "notes", insert = "game, content", patch = "content")]
pub(crate) struct Note {
    pub id: Uuid,
    pub user_id: Uuid,
    pub game: String,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateNote {
    pub game: String,
    pub content: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateNote {
    pub content: String,
}

fn validate_text(value: &str, max: usize) -> Result<(), Error> {
    if value.trim().is_empty() || value.chars().count() > max {
        Err(Error::BadRequest)
    } else {
        Ok(())
    }
}

#[allow(clippy::unused_async)]
async fn validate_create(_: &AppState, _: Uuid, input: &CreateNote) -> Result<(), Error> {
    validate_text(&input.game, 100)?;
    validate_text(&input.content, 5000)
}

#[allow(clippy::unused_async)]
async fn validate_update(
    _: &AppState,
    _: Uuid,
    _: Uuid,
    input: &UpdateNote,
) -> Result<(), Error> {
    validate_text(&input.content, 5000)
}

owned_crud_routes! {
    model: Note,
    repository: NoteRepository,
    create: CreateNote,
    update: UpdateNote,
    collection: "/users/me/notes",
    item: "/users/me/notes/{id}",
    validate_create: validate_create,
    validate_update: validate_update,
}

pub(crate) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(get))
        .routes(routes!(create))
        .routes(routes!(update))
        .routes(routes!(delete))
}

#[cfg(test)]
mod tests {
    use super::validate_text;

    #[test]
    fn rejects_empty_or_oversized_content() {
        assert!(validate_text("  ", 10).is_err());
        assert!(validate_text("hello", 3).is_err());
        assert!(validate_text("hello", 5).is_ok());
    }
}
