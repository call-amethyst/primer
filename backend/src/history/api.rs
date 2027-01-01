use super::{Elimination, Provider};
use crate::{
    AppState,
    access::{Permission, active_roles, allows},
    auth::extractor::AuthenticatedUser,
    error::Error,
    premier::henrik::Henrik,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
struct Source {
    user_id: Uuid,
    linked: bool,
    active: bool,
    pending: i64,
    games: i64,
    oldest_played_at: Option<DateTime<Utc>>,
    archive_page: Option<i32>,
    bulk_offset: Option<i32>,
    retrying: i64,
    last_poll: Option<DateTime<Utc>>,
    problem: Option<String>,
}
#[derive(Serialize, ToSchema)]
struct Profile {
    user_id: Uuid,
    agent: String,
    games: i64,
    won: i64,
    rounds: i64,
}
#[derive(Serialize, ToSchema)]
struct Status {
    configured: bool,
    premier: i64,
    competitive: i64,
    rounds: i64,
    pending: i64,
    retrying: i64,
    problem: Option<String>,
    sources: Vec<Source>,
    profiles: Vec<Profile>,
}
#[derive(Deserialize, ToSchema)]
struct Consent {
    riot_id: Option<String>,
    confirmed: bool,
}

async fn admin(state: &AppState, id: Uuid) -> Result<(), Error> {
    if allows(
        &active_roles(&state.pool, id).await?,
        Permission::Administer,
    ) {
        Ok(())
    } else {
        Err(Error::Forbidden)
    }
}

#[utoipa::path(get,path="/history",responses((status=200,body=Status)))]
async fn status(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<Status>, Error> {
    let manager = allows(
        &active_roles(&state.pool, user.id).await?,
        Permission::Administer,
    );
    let sources=sqlx::query_as!(Source,r#"SELECT u.id AS user_id,(l.user_id IS NOT NULL) AS "linked!",(s.user_id IS NOT NULL) AS "active!",
        (SELECT count(*) FROM history_queue q WHERE q.user_id=u.id) AS "pending!",
        (SELECT count(*) FROM observed_picks p WHERE p.user_id=u.id) AS "games!",s.last_poll AS "last_poll?",coalesce(s.problem,s.bulk_problem) AS "problem?",
        (SELECT min(g.played_at) FROM observed_games g JOIN observed_picks p ON p.game_id=g.riot_id
         WHERE p.user_id=u.id AND g.match_id IS NULL) AS "oldest_played_at?",s.archive_page AS "archive_page?",
        CASE WHEN NOT s.bulk_complete OR s.bulk_offset>0 THEN s.bulk_offset END AS "bulk_offset?",
        (SELECT count(*) FROM history_queue q JOIN history_retries r USING(riot_id)
         WHERE q.user_id=u.id AND r.retry_at>now()) AS "retrying!"
        FROM users u LEFT JOIN premier_links l ON l.user_id=u.id LEFT JOIN history_sources s ON s.user_id=u.id
        WHERE (u.enabled OR s.user_id IS NOT NULL) AND ($1 OR u.id=$2) ORDER BY u.name"#,manager,user.id).fetch_all(&state.pool).await?;
    let profiles=sqlx::query_as!(Profile,r#"SELECT e.user_id AS "user_id!",agent AS "agent!",count(*) AS "games!",sum(won)::bigint AS "won!",sum(total)::bigint AS "rounds!"
        FROM history_evidence e JOIN users u ON e.user_id=u.id AND u.enabled GROUP BY e.user_id,agent ORDER BY count(*) DESC,agent"#).fetch_all(&state.pool).await?;
    let totals=sqlx::query!(r#"WITH jobs AS (SELECT DISTINCT j.riot_id FROM history_jobs j WHERE j.match_id IS NULL OR NOT EXISTS(SELECT FROM observed_games g WHERE g.riot_id=j.riot_id))
        SELECT count(match_id) AS "premier!",count(*)-count(match_id) AS "competitive!",
        (SELECT count(*) FROM game_rounds) AS "rounds!",(SELECT count(*) FROM jobs) AS "pending!",
        (SELECT count(*) FROM jobs JOIN history_retries USING(riot_id) WHERE retry_at>now()) AS "retrying!",
        (SELECT problem FROM jobs JOIN history_retries USING(riot_id) ORDER BY retry_at DESC LIMIT 1) AS "problem?"
        FROM observed_games"#).fetch_one(&state.pool).await?;
    Ok(Json(Status {
        configured: Henrik::configured().is_ok(),
        sources,
        profiles,
        premier: totals.premier,
        competitive: totals.competitive,
        rounds: totals.rounds,
        pending: totals.pending,
        retrying: totals.retrying,
        problem: totals.problem,
    }))
}

#[utoipa::path(put,path="/history/players/{id}",params(("id"=Uuid,Path)),request_body=Consent,responses((status=204)))]
async fn enable(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<Consent>,
) -> Result<StatusCode, Error> {
    admin(&state, user.id).await?;
    if !input.confirmed {
        return Err(Error::BadRequest);
    }
    let provider = Henrik::configured().map_err(|_| Error::Conflict)?;
    let link = sqlx::query_scalar!("SELECT puuid FROM premier_links WHERE user_id=$1", id)
        .fetch_optional(&state.pool)
        .await?;
    let account = if let Some(existing) = link {
        if input.riot_id.is_some() {
            return Err(Error::Conflict);
        }
        existing
    } else {
        let (name, tag) = input
            .riot_id
            .as_deref()
            .and_then(|s| s.trim().split_once('#'))
            .ok_or(Error::BadRequest)?;
        if [name, tag].iter().any(|s| {
            s.trim().is_empty()
                || s.len() > 64
                || s.contains(['#', '/'])
                || matches!(*s, "." | "..")
        }) {
            return Err(Error::BadRequest);
        }
        provider.resolve(name, tag).await.map_err(|e| match e {
            crate::premier::SyncError::Http(404) => Error::NotFound,
            _ => Error::Internal,
        })?
    };
    if account.is_nil() {
        return Err(Error::BadRequest);
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query!("INSERT INTO premier_links(user_id,puuid) SELECT id,$2 FROM users WHERE id=$1 AND enabled
        ON CONFLICT(user_id) DO UPDATE SET puuid=excluded.puuid WHERE premier_links.puuid=excluded.puuid RETURNING user_id",id,account)
        .fetch_optional(&mut *tx).await?.ok_or(Error::Conflict)?;
    sqlx::query!("INSERT INTO history_sources(user_id) VALUES($1) ON CONFLICT(user_id) DO UPDATE SET page=1,next_poll=now()",id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete,path="/history/players/{id}",params(("id"=Uuid,Path)),responses((status=204)))]
async fn disable(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    if id != user.id {
        admin(&state, user.id).await?;
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query!("DELETE FROM history_sources WHERE user_id=$1", id)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM observed_games g WHERE match_id IS NULL AND NOT EXISTS(SELECT FROM observed_picks p WHERE p.game_id=g.riot_id AND p.user_id IS NOT NULL)").execute(&mut *tx).await?;
    sqlx::query!("DELETE FROM history_retries r WHERE NOT EXISTS(SELECT FROM history_jobs j WHERE j.riot_id=r.riot_id)").execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put,path="/history/sync",responses((status=204)))]
async fn refresh(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<StatusCode, Error> {
    admin(&state, user.id).await?;
    sqlx::query!("UPDATE history_sources SET next_poll=now(),bulk_at=now()")
        .execute(&state.pool)
        .await?;
    sqlx::query!("UPDATE history_retries SET retry_at=now()")
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
struct Review {
    number: i16,
    won: bool,
    outcome: String,
    site: Option<String>,
    red_ours: bool,
    events: Vec<Elimination>,
}
#[utoipa::path(get,path="/matches/{id}/rounds",params(("id"=Uuid,Path)),responses((status=200,body=Vec<Review>)))]
async fn rounds(
    _actor: AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Review>>, Error> {
    let rows=sqlx::query!(r#"SELECT r.number,r.red_won,g.red_ours AS "red_ours!",r.outcome,r.site,r.events::text AS "events!"
        FROM observed_games g JOIN game_rounds r ON r.game_id=g.riot_id WHERE g.match_id=$1 ORDER BY number"#,id).fetch_all(&state.pool).await?;
    rows.into_iter()
        .map(|r| {
            Ok(Review {
                number: r.number,
                won: r.red_won == r.red_ours,
                outcome: r.outcome,
                site: r.site,
                red_ours: r.red_ours,
                events: serde_json::from_str(&r.events).map_err(|_| Error::Internal)?,
            })
        })
        .collect::<Result<Vec<_>, Error>>()
        .map(Json)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(status))
        .routes(routes!(enable, disable))
        .routes(routes!(refresh))
        .routes(routes!(rounds))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::app_state, auth::extractor::Identity};

    #[sqlx::test(migrations = "./migrations")]
    async fn players_can_stop_their_own_import_but_cannot_manage_others(
        pool: sqlx::PgPool,
    ) -> Result<(), Error> {
        let id = Uuid::new_v4();
        let other = Uuid::new_v4();
        sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,roles,enabled) VALUES($1,'A','AAA#tag','fixture',ARRAY['player'],true)",id).execute(&pool).await?;
        sqlx::query!(
            "INSERT INTO premier_links(user_id,puuid) VALUES($1,$2)",
            id,
            Uuid::new_v4()
        )
        .execute(&pool)
        .await?;
        sqlx::query!("INSERT INTO history_sources(user_id) VALUES($1)", id)
            .execute(&pool)
            .await?;
        let state = State(app_state(pool));
        let player = || {
            AuthenticatedUser(Identity {
                id,
                name: "A".into(),
                riot_name: "AAA#tag".into(),
            })
        };
        assert!(matches!(
            refresh(player(), state.clone()).await,
            Err(Error::Forbidden)
        ));
        assert!(matches!(
            disable(player(), state.clone(), Path(other)).await,
            Err(Error::Forbidden)
        ));
        assert_eq!(
            disable(player(), state.clone(), Path(id)).await?,
            StatusCode::NO_CONTENT
        );
        let Json(summary) = status(player(), state).await?;
        assert!(
            summary
                .sources
                .first()
                .is_some_and(|s| s.linked && !s.active)
        );
        Ok(())
    }
}
