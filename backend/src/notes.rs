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
pub struct Note {
    pub id: Uuid,
    pub user_id: Uuid,
    pub game: String,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateNote {
    pub game: String,
    pub content: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateNote {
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
async fn validate_update(_: &AppState, _: Uuid, _: Uuid, input: &UpdateNote) -> Result<(), Error> {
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

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(get))
        .routes(routes!(create))
        .routes(routes!(update))
        .routes(routes!(delete))
}

#[cfg(test)]
mod tests {
    use super::{CreateNote, NoteRepository, UpdateNote, validate_text};
    use crate::error::Error;
    use sqlx::PgPool;
    use uuid::Uuid;

    async fn create_user(pool: &PgPool) -> Result<Uuid, sqlx::Error> {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, name, riot_name, password_hash) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind("Test user")
        .bind(id.to_string())
        .bind("unused test fixture")
        .execute(pool)
        .await?;
        Ok(id)
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn notes_are_owner_scoped(pool: PgPool) -> Result<(), Error> {
        let owner = create_user(&pool).await?;
        let stranger = create_user(&pool).await?;
        let repo = NoteRepository::new(pool);
        let note = repo
            .insert(
                owner,
                CreateNote {
                    game: "Valorant".to_owned(),
                    content: "Practice lineups".to_owned(),
                },
            )
            .await?;

        assert_eq!(repo.find(owner, note.id).await?.content, "Practice lineups");
        assert!(matches!(
            repo.find(stranger, note.id).await,
            Err(Error::NotFound)
        ));
        assert!(repo.list(stranger, 50, 0).await?.is_empty());
        assert!(matches!(
            repo.update(
                stranger,
                note.id,
                UpdateNote {
                    content: "Not mine".to_owned(),
                }
            )
            .await,
            Err(Error::NotFound)
        ));
        assert!(matches!(
            repo.delete(stranger, note.id).await,
            Err(Error::NotFound)
        ));
        assert_eq!(
            repo.update(
                owner,
                note.id,
                UpdateNote {
                    content: "Updated".to_owned(),
                }
            )
            .await?
            .content,
            "Updated"
        );
        repo.delete(owner, note.id).await?;
        assert!(matches!(
            repo.find(owner, note.id).await,
            Err(Error::NotFound)
        ));
        Ok(())
    }

    #[test]
    fn rejects_empty_or_oversized_content() {
        assert!(validate_text("  ", 10).is_err());
        assert!(validate_text("hello", 3).is_err());
        assert!(validate_text("hello", 5).is_ok());
    }
}
