use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    AppState,
    access::{Permission, active_roles, allows},
    auth::extractor::AuthenticatedUser,
    crud::Page,
    error::Error,
    valorant::Map,
};

#[derive(Deserialize, Serialize, ToSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct MatchId(pub Uuid);

#[derive(Deserialize, Serialize, ToSchema, Clone, Copy, sqlx::Type, strum::AsRefStr)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Kind {
    Scrim,
    Normal,
    Playoff,
    Other,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct MatchInput {
    map: Map,
    kind: Kind,
    custom_type: Option<String>,
    opponent: Option<String>,
    played_at: DateTime<Utc>,
    participants: Vec<Uuid>,
}

fn valid_label(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= 100
}

impl MatchInput {
    fn validate(&self) -> Result<(), Error> {
        let custom = match (self.kind, self.custom_type.as_deref()) {
            (Kind::Other, Some(label)) => valid_label(label),
            (Kind::Other, None) | (_, Some(_)) => false,
            (_, None) => true,
        };
        let mut seen = std::collections::HashSet::new();
        if !custom
            || self.opponent.as_deref().is_some_and(|s| !valid_label(s))
            || self.participants.iter().any(|id| !seen.insert(id))
        {
            return Err(Error::BadRequest);
        }
        Ok(())
    }
}

#[derive(Serialize, ToSchema)]
struct Game {
    id: Uuid,
    map: Map,
    kind: Kind,
    custom_type: Option<String>,
    opponent: Option<String>,
    played_at: DateTime<Utc>,
    participants: Vec<Uuid>,
    archived: bool,
    rounds_for: Option<i32>,
    rounds_against: Option<i32>,
    duration_ms: Option<i64>,
}

#[derive(Serialize, ToSchema)]
struct GameDetails {
    #[serde(flatten)]
    game: Game,
    scoreboard: Vec<PlayerStats>,
}

#[derive(Serialize, ToSchema)]
struct PlayerStats {
    ours: bool,
    user_id: Option<Uuid>,
    agent: String,
    kills: i32,
    deaths: i32,
    assists: i32,
    score: i32,
    damage: i32,
}

async fn require_manager(pool: &PgPool, actor: Uuid) -> Result<(), Error> {
    allows(&active_roles(pool, actor).await?, Permission::ManageMatches)
        .then_some(())
        .ok_or(Error::Forbidden)
}

async fn save(
    pool: &PgPool,
    actor: Uuid,
    id: Option<MatchId>,
    input: MatchInput,
) -> Result<Uuid, Error> {
    require_manager(pool, actor).await?;
    input.validate()?;
    let mut tx = pool.begin().await?;
    let id: Uuid = if let Some(MatchId(id)) = id {
        sqlx::query_scalar!(
            "UPDATE matches SET map=$1,kind=$2,custom_type=$3,opponent=$4,played_at=$5
            WHERE id=$6 AND NOT archived AND premier_team_id IS NULL RETURNING id",
            input.map,
            input.kind.as_ref(),
            input.custom_type,
            input.opponent,
            input.played_at,
            id,
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?
    } else {
        sqlx::query_scalar!(
            "INSERT INTO matches(map,kind,custom_type,opponent,played_at)
            VALUES($1,$2,$3,$4,$5) RETURNING id",
            input.map,
            input.kind.as_ref(),
            input.custom_type,
            input.opponent,
            input.played_at,
        )
        .fetch_one(&mut *tx)
        .await?
    };
    sqlx::query!("DELETE FROM match_participants WHERE match_id=$1", id)
        .execute(&mut *tx)
        .await?;
    sqlx::query!(
        "INSERT INTO match_participants(match_id,user_id) SELECT $1,unnest($2::uuid[])",
        id,
        &input.participants,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

async fn games(pool: &PgPool, id: Option<Uuid>, page: Page) -> Result<Vec<Game>, Error> {
    page.validate()?;
    let rows = sqlx::query_as!(
        Game,
        r#"SELECT m.id, m.map, m.kind AS "kind: Kind", m.custom_type, m.opponent, m.played_at,
                  m.archived, m.rounds_for, m.rounds_against, m.duration_ms,
                  ARRAY(SELECT p.user_id FROM match_participants p
                        WHERE p.match_id = m.id ORDER BY p.user_id) AS "participants!"
           FROM matches m
           WHERE CASE WHEN $1::uuid IS NULL THEN NOT m.archived ELSE m.id = $1 END
           ORDER BY played_at DESC, id LIMIT $2 OFFSET $3"#,
        id,
        page.limit,
        page.offset,
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[utoipa::path(get, path="/matches", responses((status=200,description="Active matches",body=Vec<GameDetails>)))]
async fn list(
    _actor: AuthenticatedUser,
    State(state): State<AppState>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<GameDetails>>, Error> {
    let games = games(&state.pool, None, page).await?;
    Ok(Json(
        games
            .into_iter()
            .map(|game| GameDetails {
                game,
                scoreboard: Vec::new(),
            })
            .collect(),
    ))
}

#[utoipa::path(get, path="/matches/{id}", params(("id"=Uuid, Path, description="Match")),
    responses((status=200,description="Match",body=GameDetails)))]
async fn get(
    _actor: AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<MatchId>,
) -> Result<Json<GameDetails>, Error> {
    let game = games(
        &state.pool,
        Some(id.0),
        Page {
            limit: 1,
            offset: 0,
        },
    )
    .await?
    .pop()
    .ok_or(Error::NotFound)?;
    let scoreboard = if game.rounds_for.is_some() {
        sqlx::query_as!(
            PlayerStats,
            "SELECT ours,user_id,agent,kills,deaths,assists,score,damage
             FROM premier_scores WHERE match_id=$1 ORDER BY ours DESC,score DESC,slot",
            id.0,
        )
        .fetch_all(&state.pool)
        .await?
    } else {
        Vec::new()
    };
    Ok(Json(GameDetails { game, scoreboard }))
}

#[utoipa::path(post, path="/matches", request_body=MatchInput,
    responses((status=201,description="Match ID",body=Uuid)))]
async fn create(
    AuthenticatedUser(actor): AuthenticatedUser,
    State(state): State<AppState>,
    Json(input): Json<MatchInput>,
) -> Result<(StatusCode, Json<Uuid>), Error> {
    Ok((
        StatusCode::CREATED,
        Json(save(&state.pool, actor.id, None, input).await?),
    ))
}

#[utoipa::path(put, path="/matches/{id}", request_body=MatchInput, params(("id"=Uuid, Path, description="Match")),
    responses((status=204,description="Match and participants replaced")))]
async fn replace(
    AuthenticatedUser(actor): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<MatchId>,
    Json(input): Json<MatchInput>,
) -> Result<StatusCode, Error> {
    save(&state.pool, actor.id, Some(id), input).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path="/matches/{id}", params(("id"=Uuid, Path, description="Match")),
    responses((status=204,description="Match archived")))]
async fn archive(
    AuthenticatedUser(actor): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<MatchId>,
) -> Result<StatusCode, Error> {
    require_manager(&state.pool, actor.id).await?;
    sqlx::query!(
        "UPDATE matches SET archived=true WHERE id=$1 RETURNING id",
        id.0,
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or(Error::NotFound)?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(get))
        .routes(routes!(create))
        .routes(routes!(replace))
        .routes(routes!(archive))
}

#[cfg(test)]
mod tests {
    use super::{Kind, Map, MatchInput};
    use chrono::Utc;
    use uuid::Uuid;

    #[test]
    fn only_other_requires_a_label_and_participants_are_unique() {
        let mut input = MatchInput {
            map: Map::Bind,
            kind: Kind::Other,
            custom_type: None,
            opponent: None,
            played_at: Utc::now(),
            participants: vec![],
        };
        assert!(input.validate().is_err());
        input.custom_type = Some(" ".into());
        assert!(input.validate().is_err());
        input.custom_type = Some("Friendly".into());
        assert!(input.validate().is_ok());
        input.opponent = Some(" ".into());
        assert!(input.validate().is_err());
        input.opponent = Some("Team".into());
        input.kind = Kind::Normal;
        assert!(input.validate().is_err());
        input.custom_type = None;
        assert!(input.validate().is_ok());
        input.participants = vec![Uuid::new_v4(); 2];
        assert!(input.validate().is_err());
    }
}
