use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::model::{Agent, Ranking, UpdateRankingRequest};
use crate::{AppState, auth::extractor::AuthenticatedUser, error::Error};

#[utoipa::path(get,path="/global-rankings",responses((status=200,body=Vec<Ranking>)))]
async fn list(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<Ranking>>, Error> {
    sqlx::query_as!(
        Ranking,
        "SELECT agent, rank FROM global_rankings WHERE user_id=$1 ORDER BY agent",
        user.id
    )
    .fetch_all(&state.pool)
    .await
    .map(Json)
    .map_err(Error::from)
}

#[utoipa::path(put,path="/global-rankings/{agent}",request_body=UpdateRankingRequest,params(("agent"=Agent,Path)),responses((status=204)))]
async fn set(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(agent): Path<Agent>,
    Json(input): Json<UpdateRankingRequest>,
) -> Result<StatusCode, Error> {
    sqlx::query!(
        "INSERT INTO global_rankings(user_id,agent,rank) VALUES($1,$2,$3)
        ON CONFLICT(user_id,agent) DO UPDATE SET rank=EXCLUDED.rank",
        user.id,
        agent,
        input.rank
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete,path="/global-rankings/{agent}",params(("agent"=Agent,Path)),responses((status=204)))]
async fn clear(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(agent): Path<Agent>,
) -> Result<StatusCode, Error> {
    sqlx::query!(
        "DELETE FROM global_rankings WHERE user_id=$1 AND agent=$2",
        user.id,
        agent
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(set, clear))
}
