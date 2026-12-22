use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};

use crate::{
    AppState,
    auth::extractor::AuthenticatedUser,
    error::Error,
    ranking::{
        model::{
            Agent, Map, PatchRankingsRequest, Ranking, RankingsResponse, ReplaceRankingsRequest,
            UpdateRankingRequest,
        },
        rankings::RankingUpdateResult,
    },
};

impl From<RankingUpdateResult> for StatusCode {
    fn from(value: RankingUpdateResult) -> Self {
        match value {
            RankingUpdateResult::Created => Self::CREATED,
            RankingUpdateResult::Updated => Self::OK,
        }
    }
}

/// Create or replace a ranking for a specific agent.
///
/// Returns 201 when created, 200 when updated.
#[utoipa::path(
    put,
    path = "/users/me/{map}/rankings/{agent}",
    tag = "Rankings",
    params(
        ("map" = Map, Path,
            description = "Name of the map"),
        ("agent" = Agent, Path,
            description = "Agent to rank"),
    ),
    security(("bearer_auth" = [])),
    request_body = UpdateRankingRequest,
    responses(
        (status = 200, description = "Ranking updated",
            body = Ranking),
        (status = 201, description = "Ranking created",
            body = Ranking),
        (status = 400, description = "Invalid request"),
        (status = 401, description = "Unauthorized"),
    )
)]

pub(crate) async fn put_agent_ranking(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path((map, agent)): Path<(Map, Agent)>,
    Json(payload): Json<UpdateRankingRequest>,
) -> Result<(StatusCode, Json<Ranking>), Error> {
    let ranking = Ranking {
        agent,
        rank: payload.rank,
    };
    let result = state
        .rankings
        .upsert_user_ranking(&user.id, &map, &ranking)
        .await?;

    Ok((result.into(), Json(ranking)))
}

/// Update the rank of an already-ranked agent.
///
/// Returns 404 if the ranking does not exist.
#[utoipa::path(
    patch,
    path = "/users/me/{map}/rankings/{agent}",
    tag = "Rankings",
    params(
        ("map" = Map, Path,
            description = "Name of the map"),
        ("agent" = Agent, Path,
            description = "Agent to update"),
    ),
    security(("bearer_auth" = [])),
    request_body = UpdateRankingRequest,
    responses(
        (status = 200, description = "Ranking updated",
            body = Ranking),
        (status = 400, description = "Invalid request"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Ranking not found"),
    )
)]
pub(crate) async fn patch_agent_ranking(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path((map, agent)): Path<(Map, Agent)>,
    Json(payload): Json<UpdateRankingRequest>,
) -> Result<Json<Ranking>, Error> {
    let ranking = Ranking {
        agent,
        rank: payload.rank,
    };
    state
        .rankings
        .update_user_ranking(&user.id, &map, &ranking)
        .await?;

    Ok(Json(ranking))
}

/// Replace the authenticated user's entire ranking list on a certain map.
///
/// Agents omitted from the request become unranked.
/// An empty list removes all rankings.
/// The replacement must be atomic.
#[utoipa::path(
    put,
    path = "/users/me/{map}/rankings",
    tag = "Rankings",
    params(
        ("map" = Map, Path,
            description = "Name of the map"),
    ),
    security(("bearer_auth" = [])),
    request_body = ReplaceRankingsRequest,
    responses(
        (status = 200, description = "Rankings replaced",
            body = RankingsResponse),
        (status = 400, description = "Invalid request"),
        (status = 401, description = "Unauthorized"),
        (status = 409, description = "Duplicate agents"),

    )
)]
pub(crate) async fn replace_rankings(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(map): Path<Map>,
    Json(payload): Json<ReplaceRankingsRequest>,
) -> Result<Json<RankingsResponse>, Error> {
    let rankings = state
        .rankings
        .replace_user_rankings(user.id, map, payload)
        .await?;

    Ok(Json(RankingsResponse {
        user_id: user.id,
        rankings,
    }))
}

/// Partially modify multiple rankings on a certain map.
///
/// - upsert: Create or update rankings.
/// - remove: Delete rankings.
/// - Unmentioned agents remain unchanged.
/// - The operation must be atomic.
#[utoipa::path(
    patch,
    path = "/users/me/{map}/rankings",
    tag = "Rankings",
    params(
        ("map" = Map, Path,
            description = "Name of the map"),
    ),
    security(("bearer_auth" = [])),
    request_body = PatchRankingsRequest,
    responses(
        (status = 200, description = "Rankings updated",
            body = RankingsResponse),
        (status = 400, description = "Invalid request"),
        (status = 401, description = "Unauthorized"),
        (status = 409, description = "Conflicting agents"),
    )
)]
pub(crate) async fn patch_rankings(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(map): Path<Map>,
    Json(payload): Json<PatchRankingsRequest>,
) -> Result<Json<RankingsResponse>, Error> {
    let rankings = state
        .rankings
        .patch_user_rankings(user.id, map, payload)
        .await?;

    Ok(Json(RankingsResponse {
        user_id: user.id,
        rankings,
    }))
}
