use sqlx::PgPool;
use uuid::Uuid;

use super::{Candidate, Report, Stage};
use crate::matches::Kind;

impl From<Stage> for Kind {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::League => Self::Normal,
            Stage::Playoff => Self::Playoff,
        }
    }
}

pub(super) async fn exists(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM matches WHERE riot_match_id = $1) AS "known!""#,
        id.to_string(),
    )
    .fetch_one(pool)
    .await
}

pub(super) async fn store(
    pool: &PgPool,
    game: Candidate,
    report: Report,
) -> Result<bool, super::SyncError> {
    let kind = Kind::from(game.stage);
    let mut tx = pool.begin().await?;
    let id: Option<Uuid> = sqlx::query_scalar!(
        "INSERT INTO matches (riot_match_id, premier_team_id, kind, map, opponent, played_at,
                              rounds_for, rounds_against, duration_ms)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT (riot_match_id) DO NOTHING RETURNING id",
        game.id.to_string(),
        report.team,
        kind.as_ref(),
        report.map,
        report.opponent,
        report.started,
        report.rounds_for,
        report.rounds_against,
        report.duration_ms,
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        tx.rollback().await?;
        return Ok(false);
    };
    for (slot, player) in (1_i16..).zip(report.players) {
        sqlx::query!(
            "INSERT INTO premier_scores
             (match_id,slot,ours,user_id,agent,kills,deaths,assists,score,damage)
             VALUES ($1,$2,$3,(SELECT l.user_id FROM premier_links l JOIN users u ON u.id=l.user_id
                     WHERE $3 AND u.enabled AND l.puuid=$4),$5,$6,$7,$8,$9,$10)",
            id,
            slot,
            player.ours,
            player.puuid,
            player.agent,
            player.kills,
            player.deaths,
            player.assists,
            player.score,
            player.damage,
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query!(
        "INSERT INTO match_participants(match_id,user_id)
         SELECT match_id,user_id FROM premier_scores WHERE match_id=$1 AND user_id IS NOT NULL",
        id,
    )
    .execute(&mut *tx)
    .await?;
    if let Some(observation) = report.observation {
        crate::history::insert(&mut tx, game.id, Some(id), observation).await?;
    }
    tx.commit().await?;
    Ok(true)
}
