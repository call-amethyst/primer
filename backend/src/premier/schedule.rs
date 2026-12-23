//! Provider-independent queue windows, separate from completed Riot matches.
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::valorant::Map;

#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::AsRefStr)]
#[strum(serialize_all = "lowercase")]
pub(super) enum WindowKind {
    Practice,
    Normal,
    Playoff,
}

#[derive(Clone, Debug)]
pub(super) struct Window {
    pub event: Uuid,
    pub starts: DateTime<Utc>,
    pub ends: DateTime<Utc>,
    pub kind: WindowKind,
    pub map: Option<Map>,
}

// The worker owns a single team's complete snapshot. Retain cancelled windows and
// their answers, reactivating the original UUID if the provider restores a slot.
pub(super) async fn replace(
    pool: &PgPool,
    team: Uuid,
    windows: &[Window],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let mut ids = Vec::with_capacity(windows.len());
    for window in windows {
        let id = sqlx::query_scalar!(
            "INSERT INTO premier_windows(team_id,event_id,starts_at,ends_at,kind,map)
             VALUES($1,$2,$3,$4,$5,$6)
             ON CONFLICT(team_id,event_id,starts_at) DO UPDATE
             SET ends_at=EXCLUDED.ends_at, kind=EXCLUDED.kind, map=EXCLUDED.map, active=true
             RETURNING id",
            team,
            window.event,
            window.starts,
            window.ends,
            window.kind.as_ref(),
            window.map,
        )
        .fetch_one(&mut *tx)
        .await?;
        ids.push(id);
    }
    sqlx::query!(
        "UPDATE premier_windows SET active=false
         WHERE active AND starts_at>now() AND NOT (id=ANY($1::uuid[]))",
        &ids,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = "./migrations")]
    async fn refresh_preserves_answers(pool: PgPool) -> Result<(), sqlx::Error> {
        let team = Uuid::new_v4();
        let now = Utc::now();
        let window = Window {
            event: Uuid::new_v4(),
            starts: now
                .checked_add_days(chrono::Days::new(1))
                .expect("future date"),
            ends: now
                .checked_add_days(chrono::Days::new(2))
                .expect("future date"),
            kind: WindowKind::Practice,
            map: None,
        };
        let windows = std::slice::from_ref(&window);
        replace(&pool, team, windows).await?;
        let id = sqlx::query_scalar!("SELECT id FROM premier_windows")
            .fetch_one(&pool)
            .await?;
        let user = sqlx::query_scalar!(
            "INSERT INTO users(name,riot_name,password_hash,enabled)
             VALUES('Member','Member','test',true) RETURNING id"
        )
        .fetch_one(&pool)
        .await?;
        sqlx::query!(
            "INSERT INTO attendance(window_id,user_id,status) VALUES($1,$2,'available')",
            id,
            user
        )
        .execute(&pool)
        .await?;
        replace(&pool, team, windows).await?;
        replace(&pool, team, &[]).await?;
        assert!(
            !sqlx::query_scalar!("SELECT active FROM premier_windows")
                .fetch_one(&pool)
                .await?
        );
        replace(&pool, team, windows).await?;
        let rows = sqlx::query_scalar!(
            "SELECT a.status FROM attendance a JOIN upcoming_events e ON a.event_id=e.id"
        )
        .fetch_all(&pool)
        .await?;
        assert_eq!(rows, ["available"]);
        Ok(())
    }
}
