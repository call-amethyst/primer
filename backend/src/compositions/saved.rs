use super::{
    authorize,
    model::{Pick, Request},
    plan::{LockedPlan, Plan},
    repository, solver, valid_name,
};
use crate::{
    AppState,
    access::Permission,
    auth::extractor::AuthenticatedUser,
    error::Error,
    valorant::{Agent, Map},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
struct Saved {
    id: Uuid,
    name: String,
    map: Map,
    event_id: Option<Uuid>,
    picks: Vec<Pick>,
}

#[derive(Deserialize, ToSchema)]
struct Save {
    name: String,
    request: Request,
}

#[utoipa::path(get,path="/compositions",responses((status=200,body=Vec<Saved>)))]
async fn list(
    _actor: AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<Saved>>, Error> {
    let rows = sqlx::query!(
        r#"SELECT c.id,c.name,c.map,coalesce(c.match_id,c.window_id) AS "event_id?",
 p.user_id,p.agent AS "agent!: Agent" FROM saved_comps c JOIN comp_picks p ON p.comp_id=c.id
 ORDER BY c.created_at DESC,c.id,p.user_id"#
    )
    .fetch_all(&state.pool)
    .await?;
    let mut comps = Vec::<Saved>::new();
    for r in rows {
        let pick = Pick {
            user_id: r.user_id,
            agent: r.agent,
        };
        if let Some(last) = comps.last_mut().filter(|c| c.id == r.id) {
            last.picks.push(pick);
        } else {
            comps.push(Saved {
                id: r.id,
                name: r.name,
                map: r.map,
                event_id: r.event_id,
                picks: vec![pick],
            });
        }
    }
    Ok(Json(comps))
}

#[utoipa::path(post,path="/compositions",request_body=Save,responses((status=200,body=Uuid)))]
async fn save(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Json(input): Json<Save>,
) -> Result<Json<Uuid>, Error> {
    authorize(&state.pool, user.id, Permission::Compose).await?;
    if !valid_name(&input.name) {
        return Err(Error::BadRequest);
    }
    let locked = Plan::try_from(input.request)?.into_locked()?;
    persist(&state, user.id, input.name.trim(), &locked).await
}

async fn persist(
    state: &AppState,
    author: Uuid,
    name: &str,
    locked: &LockedPlan,
) -> Result<Json<Uuid>, Error> {
    let plan = locked.plan();
    let req = plan.request();
    let choices = repository::choices(&state.pool, plan).await?;
    let ratings = repository::ratings(&state.pool, req.map).await?;
    let result = solver::generate(plan, &choices, &ratings, &solver::Pairs::new(), &[], &[])
        .results
        .into_iter()
        .next()
        .ok_or(Error::Conflict)?;
    let mut tx = state.pool.begin().await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO saved_comps(name,map,author,match_id,window_id)
 SELECT $1::text,$2::game_map,$3::uuid,
 (SELECT id FROM matches WHERE id=$4),(SELECT id FROM premier_windows WHERE id=$4)
 WHERE $4::uuid IS NULL OR EXISTS (SELECT 1 FROM upcoming_events WHERE id=$4 AND (map IS NULL OR map=$2))
 RETURNING id",
        name,
        req.map,
        author,
        req.event_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::Conflict)?;
    for p in result.picks {
        sqlx::query!(
            "INSERT INTO comp_picks(comp_id,user_id,agent) VALUES($1,$2,$3)",
            id,
            p.user_id,
            p.agent
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(id))
}

#[utoipa::path(delete,path="/compositions/{id}",params(("id"=Uuid,Path)),responses((status=204)))]
async fn delete(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    authorize(&state.pool, user.id, Permission::Compose).await?;
    sqlx::query!("DELETE FROM saved_comps WHERE id=$1", id)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list, save))
        .routes(routes!(delete))
}
