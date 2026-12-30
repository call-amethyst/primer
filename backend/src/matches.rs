mod draft;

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
    persist(pool, id, draft::Draft::try_from(input)?).await
}

async fn persist(pool: &PgPool, id: Option<MatchId>, input: draft::Draft) -> Result<Uuid, Error> {
    let (kind, custom_type) = input.kind();
    let mut tx = pool.begin().await?;
    let id: Uuid = if let Some(MatchId(id)) = id {
        sqlx::query_scalar!(
            "UPDATE matches SET map=$1,kind=$2,custom_type=$3,opponent=$4,played_at=$5
            WHERE id=$6 AND NOT archived AND premier_team_id IS NULL RETURNING id",
            input.map,
            kind.as_ref(),
            custom_type,
            input.opponent(),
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
            kind.as_ref(),
            custom_type,
            input.opponent(),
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
        input.participants(),
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

async fn games(pool: &PgPool, id: Option<Uuid>, page: Page) -> Result<Vec<Game>, Error> {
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
        page.limit(),
        page.offset(),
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
    let game = games(&state.pool, Some(id.0), Page::new(1, 0)?)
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
    use super::{Kind, Map, MatchInput, draft::Draft};
    use chrono::Utc;
    use uuid::Uuid;

    fn scrim() -> MatchInput {
        MatchInput {
            map: Map::Bind,
            kind: Kind::Scrim,
            custom_type: None,
            opponent: None,
            played_at: Utc::now(),
            participants: vec![],
        }
    }

    #[test]
    fn only_other_requires_a_label() {
        let custom = |custom_type| MatchInput {
            kind: Kind::Other,
            custom_type,
            ..scrim()
        };
        assert!(Draft::try_from(custom(None)).is_err());
        assert!(Draft::try_from(custom(Some(" ".into()))).is_err());
        let draft = Draft::try_from(custom(Some("Friendly".into()))).expect("custom match");
        assert!(matches!(draft.kind(), (Kind::Other, Some("Friendly"))));
        assert_eq!(draft.opponent(), None);

        for kind in [Kind::Scrim, Kind::Normal, Kind::Playoff] {
            let input = MatchInput {
                kind,
                ..custom(Some("Friendly".into()))
            };
            assert!(Draft::try_from(input).is_err());
        }
    }

    #[test]
    fn opponent_length_counts_characters() {
        let against = |name| MatchInput {
            opponent: Some(name),
            ..scrim()
        };
        let name = "ä".repeat(100);
        let draft = Draft::try_from(against(name.clone())).expect("valid opponent");
        assert_eq!(draft.opponent(), Some(name.as_str()));
        assert!(Draft::try_from(against("ä".repeat(101))).is_err());
        assert!(Draft::try_from(against(" ".into())).is_err());
    }

    #[test]
    fn participants_must_be_unique() {
        let player = Uuid::new_v4();
        let lineup = |participants| MatchInput {
            participants,
            ..scrim()
        };
        let draft = Draft::try_from(lineup(vec![player])).expect("one participant");
        assert_eq!(draft.participants(), &[player]);
        assert!(Draft::try_from(lineup(vec![player, player])).is_err());
    }
}
