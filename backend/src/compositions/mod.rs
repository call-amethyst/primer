mod learning;
mod model;
mod plan;
mod repository;
mod saved;
mod solver;
mod tactical;
mod tactics;
#[cfg(test)]
mod tests;
mod trained;
mod tuning;

use crate::{
    AppState,
    access::{Permission, active_roles, allows},
    auth::extractor::AuthenticatedUser,
    error::Error,
    valorant::{Agent, Map},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use model::{Preset, Rating, Request, Skill, Strategy, Suggestions};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use strum::IntoEnumIterator;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

async fn authorize(pool: &PgPool, user: Uuid, permission: Permission) -> Result<(), Error> {
    allows(&active_roles(pool, user).await?, permission)
        .then_some(())
        .ok_or(Error::Forbidden)
}

#[derive(Serialize, ToSchema)]
struct Profile {
    unavailable: Vec<Agent>,
    tactical_roles: std::collections::HashMap<Agent, tactical::TacticalRole>,
    agent_roles: std::collections::HashMap<Agent, tactics::Role>,
    ratings: Vec<Rating>,
    defaults: Strategy,
    presets: Vec<Preset>,
}

#[utoipa::path(get,path="/compositions/{map}/profile",params(("map"=Map,Path)),responses((status=200,body=Profile)))]
async fn profile(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(map): Path<Map>,
) -> Result<Json<Profile>, Error> {
    authorize(&state.pool, user.id, Permission::Compose).await?;
    Ok(Json(Profile {
        unavailable: model::map_exclusions(map).to_vec(),
        tactical_roles: Agent::iter().map(|a| (a, tactical::classify(a))).collect(),
        agent_roles: Agent::iter().map(|a| (a, tactics::role(a))).collect(),
        ratings: repository::ratings(&state.pool, map).await?,
        defaults: Strategy::defaults(map),
        presets: repository::presets(&state.pool, map).await?,
    }))
}

#[derive(Deserialize, ToSchema)]
struct Edit {
    agent: Agent,
    skill: Skill,
    value: i16,
    match_id: Option<Uuid>,
}

#[utoipa::path(put,path="/compositions/capabilities",request_body=Edit,responses((status=204)))]
async fn edit(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Json(input): Json<Edit>,
) -> Result<StatusCode, Error> {
    authorize(&state.pool, user.id, Permission::RateAbilities).await?;
    if !(0..=100).contains(&input.value) {
        return Err(Error::BadRequest);
    }
    let result = if let Some(id) = input.match_id {
        sqlx::query!(
            "INSERT INTO ability_reviews(match_id,agent,skill,value,reviewer)
 SELECT DISTINCT match_id,agent,$3::text,$4::smallint,$5::uuid FROM team_agent_history
 WHERE match_id=$1 AND agent=$2
 ON CONFLICT(match_id,agent,skill) DO UPDATE SET value=EXCLUDED.value, reviewer=EXCLUDED.reviewer",
            id,
            input.agent,
            input.skill.as_ref(),
            input.value,
            user.id
        )
        .execute(&state.pool)
        .await?
    } else {
        sqlx::query!(
            "UPDATE ability_baselines SET value=$3 WHERE agent=$1 AND skill=$2",
            input.agent,
            input.skill.as_ref(),
            input.value
        )
        .execute(&state.pool)
        .await?
    };
    if result.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

fn valid_name(name: &str) -> bool {
    (1..=60).contains(&name.trim().chars().count())
}

#[utoipa::path(put,path="/compositions/{map}/strategies",params(("map"=Map,Path)),request_body=Preset,responses((status=204)))]
async fn strategy(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(map): Path<Map>,
    Json(input): Json<Preset>,
) -> Result<StatusCode, Error> {
    authorize(&state.pool, user.id, Permission::Compose).await?;
    if !valid_name(&input.name) || !input.strategy.valid() {
        return Err(Error::BadRequest);
    }
    let json = serde_json::to_string(&input.strategy).map_err(|_| Error::Internal)?;
    sqlx::query!(
        "INSERT INTO comp_strategies(map,name,settings) VALUES($1,$2,$3::text::jsonb)
 ON CONFLICT(map,name) DO UPDATE SET settings=EXCLUDED.settings",
        map,
        input.name.trim(),
        json
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete,path="/compositions/{map}/strategies/{name}",params(("map"=Map,Path),("name"=String,Path)),responses((status=204)))]
async fn remove_strategy(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path((map, name)): Path<(Map, String)>,
) -> Result<StatusCode, Error> {
    authorize(&state.pool, user.id, Permission::Compose).await?;
    sqlx::query!(
        "DELETE FROM comp_strategies WHERE map=$1 AND name=$2",
        map,
        name
    )
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post,path="/compositions/generate",request_body=Request,responses((status=200,body=Suggestions)))]
async fn generate(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Json(input): Json<Request>,
) -> Result<Json<Suggestions>, Error> {
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    authorize(&state.pool, user.id, Permission::Compose).await?;
    let plan = plan::Plan::try_from(input)?;
    let map = plan.request().map;
    let permit = LIMIT.acquire().await.map_err(|_| Error::Internal)?;
    let choices = repository::choices(&state.pool, &plan).await?;
    let ratings = repository::ratings(&state.pool, map).await?;
    let pairs = repository::pairs(&state.pool, map).await?;
    let games = repository::games(&state.pool, map).await?;
    let ranked = if plan.request().strategy.auto_tune {
        learning::samples(&state.pool, map).await?
    } else {
        Vec::new()
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        Json(solver::generate(
            &plan, &choices, &ratings, &pairs, &games, &ranked,
        ))
    })
    .await
    .map_err(|_| Error::Internal)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(profile))
        .routes(routes!(edit))
        .routes(routes!(strategy))
        .routes(routes!(remove_strategy))
        .routes(routes!(generate))
        .merge(saved::router())
}
