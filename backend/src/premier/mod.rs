//! Single-team Premier imports. Only the adapter knows the upstream wire format.
mod henrik;

use std::{collections::HashSet, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::valorant::Map;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    League,
    Playoff,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Candidate {
    id: Uuid,
    stage: Stage,
}

struct Player {
    puuid: Uuid,
    ours: bool,
    agent: String,
    kills: i32,
    deaths: i32,
    assists: i32,
    score: i32,
    damage: i32,
}

struct Report {
    id: Uuid,
    team: Uuid,
    opponent: String,
    map: Map,
    started: DateTime<Utc>,
    duration_ms: i64,
    rounds_for: i32,
    rounds_against: i32,
    players: Vec<Player>,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("provider unavailable or curl failed")]
    Transport,
    #[error("provider returned HTTP {0}")]
    Http(u16),
    #[error("unexpected provider response")]
    Format,
    #[error("not a completed Premier match for this team")]
    Excluded,
    #[error("database operation failed")]
    Database(#[from] sqlx::Error),
}

trait PremierProvider: Send + Sync {
    fn history(&self, team: Uuid) -> impl Future<Output = Result<Vec<Candidate>, Failure>> + Send;
    fn report(&self, team: Uuid, id: Uuid) -> impl Future<Output = Result<Report, Failure>> + Send;
}

/// Start the optional worker after database migrations.
///
/// # Errors
/// Returns an error when the configured team, region or credentials are invalid.
pub fn start(pool: &PgPool) -> Result<(), String> {
    let get = |key| std::env::var(key).unwrap_or_default();
    let id = get("PRIMER_PREMIER_TEAM_ID");
    if id.trim().is_empty() {
        return Ok(());
    }
    let team = Uuid::parse_str(id.trim()).map_err(|_| "Invalid PRIMER_PREMIER_TEAM_ID")?;
    if team.is_nil() {
        return Err("Missing Premier team UUID".into());
    }
    let provider = henrik::Henrik::new(get("PRIMER_PREMIER_REGION"), get("HENRIK_API_KEY"))?;
    let pool = pool.clone();
    let _worker = tokio::spawn(async move {
        loop {
            match sync(&pool, &provider, team).await {
                Ok(count) => eprintln!("Premier sync: {count} new matches"),
                Err(error) => eprintln!("Premier sync: {error}"),
            }
            tokio::time::sleep(Duration::from_secs(900)).await;
        }
    });
    Ok(())
}

async fn sync(pool: &PgPool, provider: &impl PremierProvider, team: Uuid) -> Result<usize, Failure> {
    let history = provider.history(team).await?;
    let mut seen = HashSet::new();
    let mut count = 0;
    for game in history {
        if !seen.insert(game.id) {
            continue;
        }
        let known: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM matches WHERE riot_match_id=$1)",
        )
        .bind(game.id.to_string())
        .fetch_one(pool)
        .await?;
        if known {
            continue;
        }
        // Never hold the app's single database connection during HTTP or sleep.
        tokio::time::sleep(Duration::from_secs(3)).await;
        match provider.report(team, game.id).await {
            Ok(report) if report.team == team && report.id == game.id => {
                match store(pool, game, report).await {
                    Ok(inserted) => count += usize::from(inserted),
                    Err(error) => eprintln!("Premier {}: {error}", game.id),
                }
            }
            Ok(_) => eprintln!("Premier {}: identity mismatch", game.id),
            Err(error @ (Failure::Excluded | Failure::Format | Failure::Http(404))) => {
                eprintln!("Premier {}: {error}", game.id);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(count)
}

async fn store(pool: &PgPool, game: Candidate, report: Report) -> Result<bool, Failure> {
    let kind = match game.stage {
        Stage::League => "normal",
        Stage::Playoff => "playoff",
    };
    let mut tx = pool.begin().await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO matches (riot_match_id, premier_team_id, kind, map, opponent, played_at,
                              rounds_for, rounds_against, duration_ms)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT (riot_match_id) DO NOTHING RETURNING id",
    )
    .bind(game.id.to_string())
    .bind(report.team)
    .bind(kind)
    .bind(report.map)
    .bind(report.opponent)
    .bind(report.started)
    .bind(report.rounds_for)
    .bind(report.rounds_against)
    .bind(report.duration_ms)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        tx.rollback().await?;
        return Ok(false);
    };
    for (slot, player) in (1_i16..).zip(report.players) {
        sqlx::query(
            "INSERT INTO premier_scores
             (match_id,slot,ours,user_id,agent,kills,deaths,assists,score,damage)
             VALUES ($1,$2,$3,(SELECT l.user_id FROM premier_links l JOIN users u ON u.id=l.user_id
                     WHERE $3 AND u.enabled AND l.puuid=$4),$5,$6,$7,$8,$9,$10)",
        )
        .bind(id)
        .bind(slot)
        .bind(player.ours)
        .bind(player.puuid)
        .bind(player.agent)
        .bind(player.kills)
        .bind(player.deaths)
        .bind(player.assists)
        .bind(player.score)
        .bind(player.damage)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO match_participants(match_id,user_id)
         SELECT match_id,user_id FROM premier_scores WHERE match_id=$1 AND user_id IS NOT NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}
