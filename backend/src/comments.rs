//! One discussion per match, readable by all authenticated team members.
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    AppState,
    access::{Permission, active_roles, allows},
    auth::extractor::AuthenticatedUser,
    crud::Page,
    error::Error,
    matches::MatchId,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Content {
    round_number: Option<i16>,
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

#[derive(Serialize, ToSchema)]
struct Comment {
    round_number: Option<i16>,
    id: Uuid,
    match_id: Uuid,
    user_id: Uuid,
    content: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[utoipa::path(get, path = "/matches/{match_id}/comments",
    params(("match_id" = Uuid, Path), ("limit" = Option<i64>, Query), ("offset" = Option<i64>, Query)),
    responses((status = 200, description = "Team discussion", body = Vec<Comment>)))]
async fn list_comments(
    _user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(game): Path<MatchId>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Comment>>, Error> {
    sqlx::query!("SELECT id FROM matches WHERE id = $1", game.0)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(Error::NotFound)?;

    let comments = sqlx::query_as!(
        Comment,
        "SELECT id, match_id, user_id, content, round_number, created_at, updated_at
         FROM comments WHERE match_id = $1
         ORDER BY created_at, id LIMIT $2 OFFSET $3",
        game.0,
        page.limit(),
        page.offset(),
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(comments))
}

#[utoipa::path(get, path = "/matches/{match_id}/comments/{id}",
    params(("match_id" = Uuid, Path), ("id" = Uuid, Path)),
    responses((status = 200, description = "Comment", body = Comment)))]
async fn get_comment(
    _user: AuthenticatedUser,
    State(state): State<AppState>,
    Path((game, id)): Path<(MatchId, Uuid)>,
) -> Result<Json<Comment>, Error> {
    sqlx::query_as!(
        Comment,
        "SELECT id, match_id, user_id, content, round_number, created_at, updated_at
         FROM comments WHERE match_id = $1 AND id = $2",
        game.0,
        id,
    )
    .fetch_optional(&state.pool)
    .await?
    .map(Json)
    .ok_or(Error::NotFound)
}

#[utoipa::path(post, path = "/matches/{match_id}/comments", request_body = Content,
    params(("match_id" = Uuid, Path)),
    responses((status = 201, description = "Created", body = Comment)))]
async fn create_comment(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(game): Path<MatchId>,
    Json(input): Json<Content>,
) -> Result<(StatusCode, Json<Comment>), Error> {
    input.validate()?;
    let comment = sqlx::query_as!(
        Comment,
        "INSERT INTO comments (match_id, user_id, content, round_number, observed_id)
         SELECT m.id, $2, $3, $4, r.game_id FROM matches m
         LEFT JOIN observed_games g ON g.match_id=m.id
         LEFT JOIN game_rounds r ON r.game_id=g.riot_id AND r.number=$4
         WHERE m.id = $1 AND NOT m.archived AND ($4 IS NULL OR r.game_id IS NOT NULL)
         RETURNING id, match_id, user_id, content, round_number, created_at, updated_at",
        game.0,
        user.id,
        input.content,
        input.round_number,
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(Error::NotFound)?;
    Ok((StatusCode::CREATED, Json(comment)))
}

#[utoipa::path(patch, path = "/matches/{match_id}/comments/{id}", request_body = Content,
    params(("match_id" = Uuid, Path), ("id" = Uuid, Path)),
    responses((status = 200, description = "Updated", body = Comment)))]
async fn edit_comment(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path((game, id)): Path<(MatchId, Uuid)>,
    Json(input): Json<Content>,
) -> Result<Json<Comment>, Error> {
    input.validate()?;
    if input.round_number.is_some() {
        return Err(Error::BadRequest);
    }
    sqlx::query_as!(
        Comment,
        "UPDATE comments SET content = $4, updated_at = now()
         WHERE match_id = $1 AND id = $2 AND user_id = $3
           AND EXISTS (SELECT FROM matches WHERE id = $1 AND NOT archived)
         RETURNING id, match_id, user_id, content, round_number, created_at, updated_at",
        game.0,
        id,
        user.id,
        input.content,
    )
    .fetch_optional(&state.pool)
    .await?
    .map(Json)
    .ok_or(Error::NotFound)
}

#[utoipa::path(delete, path = "/matches/{match_id}/comments/{id}",
    params(("match_id" = Uuid, Path), ("id" = Uuid, Path)),
    responses((status = 204, description = "Deleted")))]
async fn delete_comment(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path((game, id)): Path<(MatchId, Uuid)>,
) -> Result<StatusCode, Error> {
    let roles = active_roles(&state.pool, user.id).await?;
    sqlx::query!(
        "DELETE FROM comments WHERE match_id = $1 AND id = $2 AND (user_id = $3 OR $4)
         RETURNING id",
        game.0,
        id,
        user.id,
        allows(&roles, Permission::Moderate),
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(Error::NotFound)?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_comments))
        .routes(routes!(get_comment))
        .routes(routes!(create_comment))
        .routes(routes!(edit_comment))
        .routes(routes!(delete_comment))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::app_state, auth::extractor::Identity};
    use sqlx::PgPool;

    fn member(id: Uuid) -> AuthenticatedUser {
        AuthenticatedUser(Identity {
            id,
            name: String::new(),
            riot_name: String::new(),
        })
    }

    fn body(text: &str) -> Json<Content> {
        Json(Content {
            round_number: None,
            content: text.to_owned(),
        })
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_round_comment_cannot_cross_match_boundaries(pool: PgPool) -> Result<(), Error> {
        let id = Uuid::new_v4();
        let other = Uuid::new_v4();
        let user = Uuid::new_v4();
        let game = Uuid::new_v4();
        sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,roles,enabled) VALUES($1,'A','AAA#tag','fixture',ARRAY['player'],true)",user).execute(&pool).await?;
        for m in [id, other] {
            sqlx::query!(
                "INSERT INTO matches (id, map, kind, opponent, played_at)
                 VALUES ($1, 'BIND', 'scrim', 'Visitors', now())",
                m
            )
            .execute(&pool)
            .await?;
        }
        sqlx::query!("INSERT INTO observed_games(riot_id,match_id,map,played_at,red_ours) VALUES($1,$2,'BIND',now(),true)",game,id).execute(&pool).await?;
        sqlx::query!("INSERT INTO game_rounds(game_id,number,red_won,outcome,events) VALUES($1,1,true,'Elimination','[]')",game).execute(&pool).await?;
        let state = State(app_state(pool));
        let post = |m, n| {
            create_comment(
                member(user),
                state.clone(),
                Path(MatchId(m)),
                Json(Content {
                    round_number: Some(n),
                    content: "Retake".into(),
                }),
            )
        };
        assert!(matches!(post(other, 1).await, Err(Error::NotFound)));
        assert!(matches!(post(id, 2).await, Err(Error::NotFound)));
        let (_, Json(c)) = post(id, 1).await?;
        let edited = edit_comment(
            member(user),
            state.clone(),
            Path((MatchId(id), c.id)),
            body("Save"),
        )
        .await?;
        assert_eq!(edited.0.round_number, Some(1));
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn team_discussion(pool: PgPool) -> Result<(), Error> {
        let author = Uuid::new_v4();
        let teammate = Uuid::new_v4();
        let admin = Uuid::new_v4();
        for (id, role) in [
            (author, "player"),
            (teammate, "substitute"),
            (admin, "admin"),
        ] {
            sqlx::query!(
                "INSERT INTO users (id, name, riot_name, password_hash, roles, enabled)
                 VALUES ($1, $2::text, $2::text, 'fixture', ARRAY[$2::text], true)",
                id,
                role,
            )
            .execute(&pool)
            .await?;
        }
        let game = MatchId(Uuid::new_v4());
        let other = MatchId(Uuid::new_v4());
        for id in [game, other] {
            sqlx::query!(
                "INSERT INTO matches (id, map, kind, opponent, played_at)
                 VALUES ($1, 'BIND', 'scrim', 'Visitors', now())",
                id.0,
            )
            .execute(&pool)
            .await?;
        }
        let state = State(app_state(pool));
        let post =
            |text: &str| create_comment(member(author), state.clone(), Path(game), body(text));
        let (_, Json(first)) = post("first").await?;
        let (_, Json(second)) = post("second").await?;
        assert!(matches!(post("  ").await, Err(Error::BadRequest)));

        let page = Query(Page::new(50, 0)?);
        let Json(thread) = list_comments(member(teammate), state.clone(), Path(game), page).await?;
        assert_eq!(thread.len(), 2);
        let item = || Path((game, first.id));
        let wrong = || Path((other, first.id));
        let Json(view) = get_comment(member(teammate), state.clone(), item()).await?;
        assert_eq!(view.content, "first");
        assert!(matches!(
            get_comment(member(teammate), state.clone(), wrong()).await,
            Err(Error::NotFound)
        ));

        let edit = |id| edit_comment(member(id), state.clone(), item(), body("edited"));
        for id in [teammate, admin] {
            assert!(matches!(edit(id).await, Err(Error::NotFound)));
        }
        assert_eq!(edit(author).await?.0.content, "edited");
        assert!(matches!(
            delete_comment(member(teammate), state.clone(), item()).await,
            Err(Error::NotFound)
        ));
        assert!(matches!(
            delete_comment(member(admin), state.clone(), wrong()).await,
            Err(Error::NotFound)
        ));
        assert_eq!(
            delete_comment(member(admin), state.clone(), item()).await?,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            delete_comment(member(author), state, Path((game, second.id))).await?,
            StatusCode::NO_CONTENT
        );
        Ok(())
    }
}
