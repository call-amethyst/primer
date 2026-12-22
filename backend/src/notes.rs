//! Two separate resources share the same match-scoped operations.
//! Only comments permit team reads or moderation.
use axum::{Json, extract::{Path, Query, State}, http::StatusCode};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{AppState, access::{active_roles, allows, Permission}, auth::extractor::AuthenticatedUser,
    crud::Page, error::Error, matches::MatchId};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Content {
    content: String,
}

impl Content {
    fn validate(&self) -> Result<(), Error> {
        if self.content.trim().is_empty() || self.content.chars().count() > 5000 {
            return Err(Error::BadRequest);
        }
        Ok(())
    }
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
struct Entry {
    id: Uuid,
    match_id: Uuid,
    user_id: Uuid,
    content: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Clone, Copy)]
struct Scope {
    actor: Uuid,
    game: MatchId,
}

macro_rules! match_resource {
    ($module:ident, $table:literal, $shared:literal, $collection:literal, $item:literal,
        $list:ident, $get:ident, $post:ident, $patch:ident, $delete:ident) => {
        mod $module {
            use super::*;

            pub(super) async fn read(pool: &PgPool, scope: Scope, id: Option<Uuid>, page: Page)
                -> Result<Vec<Entry>, Error> {
                page.validate()?;
                sqlx::query("SELECT id FROM matches WHERE id=$1")
                    .bind(scope.game.0).fetch_optional(pool).await?.ok_or(Error::NotFound)?;
                Ok(sqlx::query_as(concat!("SELECT * FROM ", $table,
                    " WHERE match_id=$1 AND (user_id=$2 OR $3) AND ($4::uuid IS NULL OR id=$4)
                      ORDER BY created_at,id LIMIT $5 OFFSET $6"))
                    .bind(scope.game.0).bind(scope.actor).bind($shared).bind(id)
                    .bind(page.limit).bind(page.offset).fetch_all(pool).await?)
            }

            pub(super) async fn insert(pool: &PgPool, scope: Scope, input: Content)
                -> Result<Entry, Error> {
                input.validate()?;
                sqlx::query_as(concat!("INSERT INTO ", $table,
                    " (match_id,user_id,content) SELECT id,$2,$3 FROM matches
                      WHERE id=$1 AND NOT archived RETURNING *"))
                    .bind(scope.game.0).bind(scope.actor).bind(input.content)
                    .fetch_optional(pool).await?.ok_or(Error::NotFound)
            }

            pub(super) async fn edit(pool: &PgPool, scope: Scope, id: Uuid, input: Content)
                -> Result<Entry, Error> {
                input.validate()?;
                sqlx::query_as(concat!("UPDATE ", $table,
                    " SET content=$4,updated_at=now() WHERE match_id=$1 AND user_id=$2 AND id=$3
                      AND EXISTS(SELECT FROM matches WHERE id=$1 AND NOT archived) RETURNING *"))
                    .bind(scope.game.0).bind(scope.actor).bind(id).bind(input.content)
                    .fetch_optional(pool).await?.ok_or(Error::NotFound)
            }

            pub(super) async fn remove(pool: &PgPool, scope: Scope, id: Uuid)
                -> Result<StatusCode, Error> {
                let moderator = if $shared {
                    allows(&active_roles(pool, scope.actor).await?, Permission::Moderate)
                } else {
                    false
                };
                sqlx::query(concat!("DELETE FROM ", $table,
                    " WHERE match_id=$1 AND (user_id=$2 OR $4) AND id=$3 RETURNING id"))
                    .bind(scope.game.0).bind(scope.actor).bind(id).bind(moderator)
                    .fetch_optional(pool).await?.ok_or(Error::NotFound)?;
                Ok(StatusCode::NO_CONTENT)
            }

            #[utoipa::path(get,path=$collection, params(("match_id"=Uuid,Path,description="Match"),
                ("limit"=Option<i64>,Query,description="Page size"),("offset"=Option<i64>,Query,description="Offset")),
                responses((status=200,description="Visible entries",body=Vec<Entry>)))]
            async fn $list(AuthenticatedUser(user): AuthenticatedUser, State(state): State<AppState>,
                Path(game): Path<MatchId>, Query(page): Query<Page>) -> Result<Json<Vec<Entry>>, Error> {
                Ok(Json(read(&state.pool, Scope { actor:user.id, game }, None, page).await?))
            }

            #[utoipa::path(get,path=$item, params(("match_id"=Uuid,Path,description="Match"),("id"=Uuid,Path,description="Entry")),
                responses((status=200,description="Entry",body=Entry)))]
            async fn $get(AuthenticatedUser(user): AuthenticatedUser, State(state): State<AppState>,
                Path((game,id)): Path<(MatchId,Uuid)>) -> Result<Json<Entry>, Error> {
                read(&state.pool, Scope { actor:user.id, game }, Some(id), Page { limit:1, offset:0 })
                    .await?.pop().map(Json).ok_or(Error::NotFound)
            }

            #[utoipa::path(post,path=$collection, request_body=Content,params(("match_id"=Uuid,Path,description="Match")),
                responses((status=201,description="Created",body=Entry)))]
            async fn $post(AuthenticatedUser(user): AuthenticatedUser, State(state): State<AppState>,
                Path(game): Path<MatchId>, Json(input): Json<Content>) -> Result<(StatusCode,Json<Entry>), Error> {
                Ok((StatusCode::CREATED,Json(insert(&state.pool, Scope { actor:user.id, game },input).await?)))
            }

            #[utoipa::path(patch,path=$item,request_body=Content,params(("match_id"=Uuid,Path,description="Match"),("id"=Uuid,Path,description="Entry")),
                responses((status=200,description="Updated",body=Entry)))]
            async fn $patch(AuthenticatedUser(user): AuthenticatedUser, State(state): State<AppState>,
                Path((game,id)): Path<(MatchId,Uuid)>, Json(input): Json<Content>) -> Result<Json<Entry>, Error> {
                Ok(Json(edit(&state.pool, Scope { actor:user.id, game },id,input).await?))
            }

            #[utoipa::path(delete,path=$item,params(("match_id"=Uuid,Path,description="Match"),("id"=Uuid,Path,description="Entry")),
                responses((status=204,description="Deleted")))]
            async fn $delete(AuthenticatedUser(user): AuthenticatedUser, State(state): State<AppState>,
                Path((game,id)): Path<(MatchId,Uuid)>) -> Result<StatusCode, Error> {
                remove(&state.pool, Scope { actor:user.id, game },id).await
            }

            pub(super) fn router() -> OpenApiRouter<AppState> {
                OpenApiRouter::new().routes(routes!($list)).routes(routes!($get))
                    .routes(routes!($post)).routes(routes!($patch)).routes(routes!($delete))
            }
        }
    };
}

match_resource!(private, "match_notes", false, "/matches/{match_id}/notes", "/matches/{match_id}/notes/{id}",
    list_notes, get_note, create_note, edit_note, delete_note);
match_resource!(shared, "comments", true, "/matches/{match_id}/comments", "/matches/{match_id}/comments/{id}",
    list_comments, get_comment, create_comment, edit_comment, delete_comment);

pub(crate) fn router() -> OpenApiRouter<AppState> {
    private::router().merge(shared::router())
}

#[cfg(test)]
mod tests {
    use super::{Content, MatchId, Page, Scope, private, shared};
    use crate::error::Error;
    use sqlx::PgPool;
    use uuid::Uuid;

    fn body(text: &str) -> Content {
        Content { content: text.to_owned() }
    }

    const fn page() -> Page {
        Page { limit: 50, offset: 0 }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn privacy_and_moderation(pool: PgPool) -> Result<(), Error> {
        let player = Uuid::new_v4();
        let admin = Uuid::new_v4();
        for (id, role) in [(player, "player"), (admin, "admin")] {
            sqlx::query("INSERT INTO users(id,name,riot_name,password_hash,roles,enabled)
                VALUES($1,$2,$2,'fixture',ARRAY[$2::text],true)")
                .bind(id).bind(role).execute(&pool).await?;
        }
        let game = MatchId(Uuid::new_v4());
        let other = MatchId(Uuid::new_v4());
        for id in [game,other] {
            sqlx::query("INSERT INTO matches(id,map,kind,opponent,played_at)
                VALUES($1,'BIND','scrim','Visitors',now())")
                .bind(id.0).execute(&pool).await?;
        }
        let author = Scope { actor:player, game };
        let moderator = Scope { actor:admin, game };
        let note = private::insert(&pool, author, body("personal")).await?;
        assert!(private::read(&pool, moderator, None, page()).await?.is_empty());
        assert!(matches!(private::remove(&pool, moderator, note.id).await, Err(Error::NotFound)));
        assert!(matches!(private::edit(&pool, moderator, note.id, body("change")).await, Err(Error::NotFound)));
        assert!(private::read(&pool, Scope { game:other, ..author }, Some(note.id), page()).await?.is_empty());
        let comment = shared::insert(&pool, author, body("first")).await?;
        shared::insert(&pool, author, body("second")).await?;
        assert_eq!(shared::read(&pool, moderator, None, page()).await?.len(), 2);
        assert!(matches!(shared::edit(&pool, moderator, comment.id, body("rewrite")).await, Err(Error::NotFound)));
        assert!(matches!(shared::remove(&pool, Scope { game:other, ..moderator }, comment.id).await, Err(Error::NotFound)));
        assert_eq!(shared::remove(&pool, moderator, comment.id).await?, axum::http::StatusCode::NO_CONTENT);
        assert_eq!(private::read(&pool, author, None, page()).await?.len(), 1);
        assert!(matches!(shared::insert(&pool, author, body("  ")).await, Err(Error::BadRequest)));
        Ok(())
    }
}
