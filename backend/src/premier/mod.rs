//! Single-team Premier imports. Only the adapter knows the upstream wire format.
pub(crate) mod henrik;
mod repository;
mod schedule;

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
    observation: Option<crate::history::Game>,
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
#[non_exhaustive]
pub enum SyncError {
    #[error("invalid PRIMER_PREMIER_TEAM_ID")]
    InvalidTeam,
    #[error("missing or invalid PRIMER_PREMIER_REGION")]
    InvalidRegion,
    #[error("missing or invalid HENRIK_API_KEY")]
    InvalidKey,
    #[error("provider request failed")]
    Transport(#[from] reqwest::Error),
    #[error("provider returned HTTP {0}")]
    Http(u16),
    #[error("provider response exceeds the size limit")]
    BodyTooLarge,
    #[error("invalid provider JSON")]
    Decode(#[from] serde_json::Error),
    #[error("inconsistent provider response")]
    Format,
    #[error("not a completed Premier match for this team")]
    Excluded,
    #[error("database operation failed")]
    Database(#[from] sqlx::Error),
}

trait PremierProvider: Send + Sync {
    fn windows(
        &self,
        team: Uuid,
    ) -> impl Future<Output = Result<Vec<schedule::Window>, SyncError>> + Send;
    fn history(&self, team: Uuid)
    -> impl Future<Output = Result<Vec<Candidate>, SyncError>> + Send;
    fn report(
        &self,
        team: Uuid,
        id: Uuid,
    ) -> impl Future<Output = Result<Report, SyncError>> + Send;
}

/// Start the optional worker after database migrations.
///
/// # Errors
/// Returns an error when the configured team, region or credentials are invalid.
pub fn start(pool: &PgPool) -> Result<(), SyncError> {
    let get = |key| std::env::var(key).unwrap_or_default();
    let id = get("PRIMER_PREMIER_TEAM_ID");
    if !get("HENRIK_API_KEY").is_empty() {
        let provider = henrik::Henrik::configured()?;
        let pool = pool.clone();
        let _history = tokio::spawn(async move {
            crate::history::run(&pool, &provider).await;
        });
    }
    if id.trim().is_empty() {
        return Ok(());
    }
    let team = Uuid::parse_str(id.trim())
        .ok()
        .filter(|id| !id.is_nil())
        .ok_or(SyncError::InvalidTeam)?;
    let provider = henrik::Henrik::new(&get("PRIMER_PREMIER_REGION"), &get("HENRIK_API_KEY"))?;
    let pool = pool.clone();
    let _worker = tokio::spawn(async move {
        loop {
            if let Err(error) = refresh_schedule(&pool, &provider, team).await {
                eprintln!("Premier schedule: {error}");
                if matches!(error, SyncError::Http(401 | 403 | 429)) {
                    tokio::time::sleep(Duration::from_mins(15)).await;
                    continue;
                }
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
            match sync(&pool, &provider, team).await {
                Ok(count) => eprintln!("Premier sync: {count} new matches"),
                Err(error) => eprintln!("Premier sync: {error}"),
            }
            tokio::time::sleep(Duration::from_mins(15)).await;
        }
    });
    Ok(())
}

async fn refresh_schedule(
    pool: &PgPool,
    provider: &impl PremierProvider,
    team: Uuid,
) -> Result<(), SyncError> {
    let windows = provider.windows(team).await?;
    schedule::replace(pool, team, &windows).await?;
    Ok(())
}

async fn sync(
    pool: &PgPool,
    provider: &impl PremierProvider,
    team: Uuid,
) -> Result<usize, SyncError> {
    let history = provider.history(team).await?;
    let mut seen = HashSet::new();
    let mut count = 0_usize;
    for game in history.into_iter().filter(|game| seen.insert(game.id)) {
        if repository::exists(pool, game.id).await? {
            continue;
        }
        // Never hold the app's single database connection during HTTP or sleep.
        tokio::time::sleep(Duration::from_secs(3)).await;
        match provider.report(team, game.id).await {
            Ok(report) if report.team == team && report.id == game.id => {
                match repository::store(pool, game, report).await {
                    Ok(inserted) => count = count.saturating_add(usize::from(inserted)),
                    Err(error) => eprintln!("Premier {}: {error}", game.id),
                }
            }
            Ok(_) => eprintln!("Premier {}: identity mismatch", game.id),
            Err(
                error @ (SyncError::Excluded
                | SyncError::Format
                | SyncError::Decode(_)
                | SyncError::Http(404)),
            ) => {
                eprintln!("Premier {}: {error}", game.id);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(count)
}
