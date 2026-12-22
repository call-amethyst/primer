//! Team availability is independent of the lineup that ultimately plays.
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
    AppState, auth::extractor::AuthenticatedUser, crud::Page, error::Error, valorant::Map,
};

#[derive(Deserialize, Serialize, ToSchema, sqlx::Type, strum::AsRefStr, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
enum Status {
    Available,
    Unknown,
    Unavailable,
}

#[derive(Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
enum EventKind {
    Practice,
    Scrim,
    Normal,
    Playoff,
    Other,
}

#[derive(Serialize, ToSchema)]
struct Event {
    id: Uuid,
    starts_at: DateTime<Utc>,
    ends_at: Option<DateTime<Utc>>,
    kind: EventKind,
    custom_type: Option<String>,
    map: Option<Map>,
    opponent: Option<String>,
    premier: bool,
    my_status: Option<Status>,
}

#[derive(Serialize, ToSchema)]
struct Response {
    user_id: Uuid,
    name: String,
    status: Option<Status>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Answer {
    status: Status,
}

#[utoipa::path(get, path="/schedule",
    responses((status=200, description="Upcoming matches and Premier queue windows", body=Vec<Event>)))]
async fn schedule(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Event>>, Error> {
    page.validate()?;
    sqlx::query_as!(
        Event,
        r#"SELECT e.id AS "id!", e.starts_at AS "starts_at!", e.ends_at AS "ends_at?",
                  e.kind AS "kind!: EventKind", e.custom_type AS "custom_type?", e.map AS "map?: Map",
                  e.opponent AS "opponent?", e.premier AS "premier!", a.status AS "my_status?: Status"
           FROM upcoming_events e LEFT JOIN attendance a ON a.event_id=e.id AND a.user_id=$1
           ORDER BY e.starts_at, e.id LIMIT $2 OFFSET $3"#,
        user.id,
        page.limit,
        page.offset,
    )
    .fetch_all(&state.pool)
    .await
    .map(Json)
    .map_err(Error::from)
}

#[utoipa::path(get, path="/schedule/{id}/attendance", params(("id"=Uuid, Path)),
    responses((status=200, description="Enabled teammates, null means unanswered", body=Vec<Response>),
               (status=404, description="No upcoming event")))]
async fn responses(
    _actor: AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Response>>, Error> {
    let rows = sqlx::query_as!(
        Response,
        r#"SELECT u.id AS user_id, u.name, a.status AS "status?: Status"
           FROM users u LEFT JOIN attendance a ON a.user_id=u.id AND a.event_id=$1
           WHERE u.enabled AND EXISTS(SELECT 1 FROM upcoming_events WHERE id=$1)
           ORDER BY u.name, u.id"#,
        id,
    )
    .fetch_all(&state.pool)
    .await?;
    if rows.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(Json(rows))
}

// Lock the actual parent until commit so archiving and schedule refresh serialize with writes.
async fn save(
    pool: &PgPool,
    id: Uuid,
    user: Uuid,
    status: Option<Status>,
) -> Result<StatusCode, Error> {
    let mut tx = pool.begin().await?;
    let target = sqlx::query!(
        r#"SELECT
            (SELECT id FROM matches WHERE id=$1 AND NOT archived AND premier_team_id IS NULL
                AND played_at > statement_timestamp() FOR SHARE) AS "match_id?",
            (SELECT id FROM premier_windows WHERE id=$1 AND active
                AND starts_at > statement_timestamp() FOR SHARE) AS "window_id?""#,
        id,
    )
    .fetch_one(&mut *tx)
    .await?;
    if target.match_id.is_some() == target.window_id.is_some() {
        return Err(Error::NotFound);
    }

    if let Some(status) = status {
        sqlx::query!(
            "INSERT INTO attendance(match_id,window_id,user_id,status) VALUES($1,$2,$3,$4)
             ON CONFLICT(event_id,user_id) DO UPDATE SET status=EXCLUDED.status",
            target.match_id,
            target.window_id,
            user,
            status.as_ref(),
        )
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query!(
            "DELETE FROM attendance WHERE event_id=$1 AND user_id=$2",
            id,
            user
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path="/schedule/{id}/attendance", request_body=Answer, params(("id"=Uuid, Path)),
    responses((status=204, description="My response saved"), (status=404, description="No upcoming event")))]
async fn respond(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(answer): Json<Answer>,
) -> Result<StatusCode, Error> {
    save(&state.pool, id, user.id, Some(answer.status)).await
}

#[utoipa::path(delete, path="/schedule/{id}/attendance", params(("id"=Uuid, Path)),
    responses((status=204, description="My response cleared"), (status=404, description="No upcoming event")))]
async fn clear(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    save(&state.pool, id, user.id, None).await
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(schedule))
        .routes(routes!(responses, respond, clear))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::app_state, auth::extractor::Identity};

    fn actor(id: Uuid) -> AuthenticatedUser {
        AuthenticatedUser(Identity {
            id,
            name: String::new(),
            riot_name: String::new(),
        })
    }

    #[test]
    fn rejects_spoofed_identity_and_invalid_answers() {
        assert!(serde_json::from_str::<Answer>(r#"{"status":"yes"}"#).is_err());
        assert!(serde_json::from_str::<Answer>(r#"{"status":"available","user_id":"x"}"#).is_err());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn personal_answers(pool: PgPool) -> Result<(), Error> {
        let state = app_state(pool.clone());
        let _router = crate::app::build_app(pool.clone());
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        sqlx::query!(
            "INSERT INTO users(id,name,riot_name,password_hash,enabled)
             VALUES($1,'A','A','test',true),($2,'B','B','test',true)",
            a,
            b,
        )
        .execute(&pool)
        .await?;
        let id = sqlx::query_scalar!(
            "INSERT INTO matches(kind,map,opponent,played_at)
             VALUES('scrim','BIND','Visitors',now()+interval '1 day') RETURNING id"
        )
        .fetch_one(&pool)
        .await?;
        save(&pool, id, a, Some(Status::Available)).await?;
        save(&pool, id, b, Some(Status::Unavailable)).await?;
        save(&pool, id, a, Some(Status::Unknown)).await?;
        let page = Query(Page {
            limit: 10,
            offset: 0,
        });
        let Json(events) = schedule(actor(a), State(state.clone()), page).await?;
        assert_eq!(events.len(), 1);
        assert_eq!(
            events.first().and_then(|e| e.my_status.as_ref()),
            Some(&Status::Unknown)
        );
        clear(actor(a), State(state.clone()), Path(id)).await?;
        let Json(team) = responses(actor(b), State(state), Path(id)).await?;
        assert_eq!(team.len(), 2);
        assert!(team.iter().any(|r| r.user_id == a && r.status.is_none()));
        assert!(
            team.iter()
                .any(|r| r.user_id == b && r.status == Some(Status::Unavailable))
        );
        sqlx::query!("UPDATE matches SET archived=true WHERE id=$1", id)
            .execute(&pool)
            .await?;
        assert!(matches!(
            save(&pool, id, b, None).await,
            Err(Error::NotFound)
        ));
        sqlx::query!(
            "UPDATE matches SET archived=false,played_at=now() WHERE id=$1",
            id
        )
        .execute(&pool)
        .await?;
        assert!(matches!(
            save(&pool, id, a, Some(Status::Available)).await,
            Err(Error::NotFound)
        ));
        Ok(())
    }
}
