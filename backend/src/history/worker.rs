use super::{Game, Provider, SyncError, insert};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

pub async fn run(pool: &PgPool, provider: &impl Provider) {
    let mut scans = Scans::default();
    loop {
        let delay = match tick(pool, provider, &mut scans).await {
            Ok(true) | Err(SyncError::Http(429)) => continue,
            Ok(false) => 10,
            Err(error) => {
                eprintln!("History sync: {error}");
                if matches!(error, SyncError::Http(401 | 403)) {
                    300
                } else {
                    15
                }
            }
        };
        tokio::time::sleep(Duration::from_secs(delay)).await;
    }
}

async fn tick(
    pool: &PgPool,
    provider: &impl Provider,
    scans: &mut Scans,
) -> Result<bool, SyncError> {
    let polled = discover(pool, provider).await?;
    drain(pool, provider, scans, polled).await
}

async fn discover(pool: &PgPool, provider: &impl Provider) -> Result<bool, SyncError> {
    // Discover one page per turn. Polling rotates between members and cannot starve downloads.
    let source = sqlx::query!(
        r#"SELECT s.user_id,l.puuid,
        CASE WHEN next_poll<=now() THEN page ELSE archive_page END AS "page!",
        (next_poll>now()) AS "archive!", archive_head FROM history_sources s
        JOIN premier_links l USING(user_id) JOIN users u ON u.id=s.user_id AND u.enabled
        WHERE least(next_poll,archive_at)<=now()
        ORDER BY least(next_poll,archive_at),user_id LIMIT 1"#
    )
    .fetch_optional(pool)
    .await?;
    if let Some(s) = &source {
        let result = provider.competitive(s.puuid, s.page).await.and_then(|ids| {
            if s.archive && s.archive_head.is_some() && ids.first() == s.archive_head.as_ref() {
                Err(SyncError::Format)
            } else {
                Ok(ids)
            }
        });
        match result {
            Ok(ids) => {
                let mut tx = pool.begin().await?;
                let added=sqlx::query!("INSERT INTO history_queue(riot_id,user_id)
                    SELECT x.id,s.user_id FROM unnest($1::uuid[]) x(id) CROSS JOIN history_sources s WHERE s.user_id=$2
                    AND NOT EXISTS(SELECT FROM observed_picks WHERE game_id=x.id AND user_id=$2)
                    ON CONFLICT DO NOTHING",&ids,s.user_id).execute(&mut *tx).await?.rows_affected();
                let next = next_page(s.page, ids.len(), s.archive, added);
                sqlx::query!(
                    "UPDATE history_sources SET
                     page=CASE WHEN $2 THEN page ELSE coalesce($3,1) END,
                     next_poll=CASE WHEN $2 THEN next_poll WHEN $3 IS NULL
                         THEN now()+interval '1 hour' ELSE now()+interval '2 seconds' END,
                     archive_page=CASE WHEN $2 THEN $3 ELSE archive_page END,
                     archive_head=CASE WHEN $2 THEN $4 ELSE archive_head END,
                     archive_at=CASE WHEN NOT $2 THEN archive_at WHEN $3 IS NOT NULL
                         THEN now()+interval '2 seconds' END,
                     last_poll=now(),problem=null WHERE user_id=$1
                     AND (CASE WHEN $2 THEN archive_page ELSE page END)=$5",
                    s.user_id,
                    s.archive,
                    next,
                    ids.first().copied(),
                    s.page
                )
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
            }
            Err(error @ SyncError::Http(429)) => return Err(error),
            Err(error) => {
                sqlx::query!("UPDATE history_sources SET next_poll=CASE WHEN $3 THEN next_poll ELSE now()+interval '15 minutes' END,archive_at=CASE WHEN $3 THEN now()+interval '15 minutes' ELSE archive_at END,problem=$2 WHERE user_id=$1 AND (NOT $3 OR archive_page IS NOT NULL)",s.user_id,error.to_string(),s.archive).execute(pool).await?;
                if matches!(error, SyncError::Http(401)) {
                    return Err(error);
                }
            }
        }
    }
    Ok(source.is_some())
}

// A known page is a boundary only for hourly polls. A backfill may have gaps.
const fn next_page(page: i32, count: usize, archive: bool, added: u64) -> Option<i32> {
    if count >= 20 && (archive || added > 0) {
        page.checked_add(1)
    } else {
        None
    }
}

const fn retry_minutes(error: &SyncError) -> Option<i32> {
    match error {
        // Authentication and rate limiting affect all jobs. Keep the current one ready.
        SyncError::Http(401 | 429) | SyncError::Database(_) => None,
        SyncError::Transport(_) | SyncError::Http(408 | 500..=599) => Some(2),
        _ => Some(360),
    }
}

async fn drain(
    pool: &PgPool,
    provider: &impl Provider,
    scans: &mut Scans,
    polled: bool,
) -> Result<bool, SyncError> {
    let job = sqlx::query!(
        r#"SELECT j.riot_id AS "id!",j.match_id AS "match_id?",j.team AS "team?"
        FROM history_jobs j LEFT JOIN history_retries r USING(riot_id)
        WHERE (retry_at IS NULL OR retry_at<=now()) AND (j.match_id IS NULL OR NOT EXISTS(
        SELECT FROM observed_games g WHERE g.riot_id=j.riot_id))
        ORDER BY priority DESC NULLS LAST,j.riot_id LIMIT 1"#
    )
    .fetch_optional(pool)
    .await?;
    let Some(job) = job else {
        scans.0.clear();
        return Ok(polled);
    };
    if job.match_id.is_none() && scans.fill(pool, provider).await? {
        return Ok(true);
    }
    let result = match provider.game(job.id, job.team).await {
        Ok(game) => store(pool, job.id, job.match_id, game).await,
        Err(e) => Err(e),
    };
    if let Err(error) = result {
        let Some(minutes) = retry_minutes(&error) else {
            return Err(error);
        };
        sqlx::query!(
            "INSERT INTO history_retries(riot_id,retry_at,problem)
        VALUES ($1,now()+make_interval(mins => $3::int),$2)
        ON CONFLICT(riot_id) DO UPDATE SET retry_at=excluded.retry_at,problem=excluded.problem",
            job.id,
            error.to_string(),
            minutes
        )
        .execute(pool)
        .await?;
    }
    Ok(true)
}

// A scan is only a shortcut over durable jobs. A restart may revisit a page,
// but only IDs still pending for this account are eligible for insertion.
#[derive(Default)]
struct Scans(std::collections::BTreeMap<Uuid, Scan>);

#[derive(Default)]
enum Scan {
    #[default]
    Start,
    Continue {
        offset: usize,
        head: Uuid,
    },
    Finished,
}

impl Scan {
    const fn offset(&self) -> Option<usize> {
        match self {
            Self::Start => Some(0),
            Self::Continue { offset, .. } => Some(*offset),
            Self::Finished => None,
        }
    }

    fn advance(&mut self, count: usize, first: Option<Uuid>) {
        let next = self.offset().and_then(|n| n.checked_add(count));
        let previous = match self {
            Self::Continue { head, .. } => Some(*head),
            _ => None,
        };
        *self = match (count, first, next) {
            (10, Some(head), Some(offset)) if first != previous => Self::Continue { offset, head },
            _ => Self::Finished,
        };
    }
}

impl Scans {
    async fn fill(&mut self, pool: &PgPool, provider: &impl Provider) -> Result<bool, SyncError> {
        use std::collections::{BTreeMap, HashSet};

        let rows = sqlx::query!(
            r#"SELECT l.puuid AS "account!", q.riot_id AS "id!"
        FROM history_queue q JOIN premier_links l USING(user_id)
        JOIN users u ON u.id=q.user_id AND u.enabled
        LEFT JOIN history_retries r USING(riot_id)
        WHERE retry_at IS NULL OR retry_at<=now()
        ORDER BY l.puuid"#
        )
        .fetch_all(pool)
        .await?;
        let mut pending = BTreeMap::<Uuid, HashSet<Uuid>>::new();
        for row in rows {
            pending.entry(row.account).or_default().insert(row.id);
        }
        self.0.retain(|account, _| pending.contains_key(account));
        let Some((account, mut ids)) = pending
            .into_iter()
            .filter(|(account, ids)| {
                ids.len() >= 4 && !matches!(self.0.get(account), Some(Scan::Finished))
            })
            .max_by_key(|(_, ids)| ids.len())
        else {
            return Ok(false);
        };
        let scan = self.0.entry(account).or_default();
        let Some(start) = scan.offset() else {
            return Ok(false);
        };
        let batch = match provider.batch(account, start).await {
            Ok(batch) => batch,
            Err(error @ SyncError::Http(401 | 429)) => return Err(error),
            Err(error) => {
                eprintln!("History batch unavailable ({error}), using individual reports");
                *scan = Scan::Finished;
                return Ok(false);
            }
        };
        scan.advance(batch.count, batch.games.first().map(|(id, _)| *id));
        let mut imported = 0_usize;
        for (id, game) in batch.games {
            if ids.remove(&id) {
                match store(pool, id, None, game).await {
                    Ok(()) => imported = imported.saturating_add(1),
                    Err(SyncError::Excluded) => (),
                    Err(error) => return Err(error),
                }
            }
        }
        eprintln!(
            "History batch: {imported} imported from {} reports",
            batch.count
        );
        Ok(imported > 0)
    }
}

async fn store(
    pool: &PgPool,
    id: Uuid,
    match_id: Option<Uuid>,
    game: Game,
) -> Result<(), SyncError> {
    let mut tx = pool.begin().await?;
    if let Some(m) = match_id {
        let count = i32::try_from(game.rounds.len()).map_err(|_| SyncError::Format)?;
        let wins = i32::try_from(
            game.rounds
                .iter()
                .filter(|r| Some(r.red_won) == game.red_ours)
                .count(),
        )
        .map_err(|_| SyncError::Format)?;
        sqlx::query!("SELECT id FROM matches WHERE id=$1 AND riot_match_id=$2 AND map=$3 AND rounds_for=$4 AND rounds_for+rounds_against=$5 AND NOT archived FOR SHARE",m,id.to_string(),game.map,wins,count).fetch_optional(&mut *tx).await?.ok_or(SyncError::Format)?;
    } else {
        let accounts = game.players.iter().map(|p| p.account).collect::<Vec<_>>();
        sqlx::query!("SELECT q.user_id FROM history_queue q JOIN premier_links l USING(user_id)
            JOIN users u ON u.id=q.user_id AND u.enabled WHERE q.riot_id=$1 AND l.puuid=ANY($2) FOR SHARE",id,&accounts)
            .fetch_optional(&mut *tx).await?.ok_or(SyncError::Excluded)?;
        // A newly linked teammate can trigger a fresh, deduplicated import of a shared game.
        sqlx::query!(
            "DELETE FROM observed_games WHERE riot_id=$1 AND match_id IS NULL",
            id
        )
        .execute(&mut *tx)
        .await?;
    }
    insert(&mut tx, id, match_id, game).await?;
    sqlx::query!("DELETE FROM history_queue WHERE riot_id=$1", id)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM history_retries WHERE riot_id=$1", id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        history::{Player, Round},
        valorant::Map,
    };
    use chrono::Utc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn bulk_scan_passes_two_hundred_and_stops_on_a_repeated_page() {
        let mut scan = Scan::default();
        for n in 1..=21 {
            scan.advance(10, Some(Uuid::from_u128(n)));
        }
        assert_eq!(scan.offset(), Some(210));
        scan.advance(10, Some(Uuid::from_u128(21)));
        assert_eq!(scan.offset(), None);
    }

    #[test]
    fn only_recent_polls_stop_at_a_full_known_page() {
        assert_eq!(next_page(10, 20, true, 0), Some(11));
        assert_eq!(next_page(11, 20, false, 0), None);
        assert_eq!(next_page(11, 20, false, 2), Some(12));
        assert_eq!(next_page(12, 3, true, 3), None);
        assert_eq!(next_page(12, 0, true, 0), None);
    }

    #[test]
    fn separate_global_throttling_from_report_retries() {
        assert_eq!(retry_minutes(&SyncError::Http(429)), None);
        assert_eq!(retry_minutes(&SyncError::Http(401)), None);
        assert_eq!(retry_minutes(&SyncError::Http(503)), Some(2));
        assert_eq!(retry_minutes(&SyncError::Format), Some(360));
    }

    struct Fake {
        id: Uuid,
        second: Uuid,
        fail_discovery: bool,
        account: Uuid,
        calls: AtomicUsize,
    }

    #[allow(
        clippy::unused_async_trait_impl,
        reason = "In-memory provider implements the same asynchronous interface as HTTP"
    )]
    impl Provider for Fake {
        async fn batch(&self, _: Uuid, _: usize) -> Result<super::super::Batch, SyncError> {
            let game = self.game(self.id, None).await?;
            let another = self.game(self.id, None).await?;
            Ok(super::super::Batch {
                count: 2,
                ids: vec![self.id, self.second],
                games: vec![(self.id, game), (self.second, another)],
            })
        }
        async fn resolve(&self, _: &str, _: &str) -> Result<Uuid, SyncError> {
            Ok(self.account)
        }
        async fn competitive(&self, _: Uuid, page: i32) -> Result<Vec<Uuid>, SyncError> {
            if self.fail_discovery {
                return Err(SyncError::Http(404));
            }
            if page == 10 {
                return Ok((1..=20).map(Uuid::from_u128).collect());
            }
            Ok(vec![self.id, self.id])
        }
        async fn game(&self, id: Uuid, _: Option<Uuid>) -> Result<Game, SyncError> {
            assert_eq!(id, self.id);
            self.calls.fetch_add(1, Ordering::Relaxed);
            let players = [
                "JETT", "SOVA", "OMEN", "SAGE", "RAZE", "VIPER", "YORU", "NEON", "FADE", "ISO",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, a)| Player {
                red: i < 5,
                agent: a.into(),
                account: if i == 0 { self.account } else { Uuid::new_v4() },
            })
            .collect();
            let rounds = (0..20)
                .map(|i| Round {
                    red_won: i < 13,
                    outcome: "Elimination".into(),
                    site: None,
                    events: vec![],
                })
                .collect();
            Ok(Game {
                map: Map::Bind,
                started: Utc::now(),
                red_ours: None,
                players,
                rounds,
            })
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn resume_import_from_an_existing_queue(pool: PgPool) -> Result<(), SyncError> {
        let provider = Fake {
            id: Uuid::new_v4(),
            account: Uuid::new_v4(),
            second: Uuid::new_v4(),
            fail_discovery: false,
            calls: AtomicUsize::new(0),
        };
        let user = Uuid::new_v4();
        sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,roles,enabled) VALUES($1,'A','AAA#tag','fixture',ARRAY['player'],true)",user).execute(&pool).await?;
        sqlx::query!(
            "INSERT INTO premier_links(user_id,puuid) VALUES($1,$2)",
            user,
            provider.account
        )
        .execute(&pool)
        .await?;
        sqlx::query!("INSERT INTO history_sources(user_id) VALUES($1)", user)
            .execute(&pool)
            .await?;
        let ids = vec![provider.id, provider.second, Uuid::new_v4(), Uuid::new_v4()];
        sqlx::query!("INSERT INTO history_queue(riot_id,user_id)
                    SELECT x.id,s.user_id FROM unnest($1::uuid[]) x(id) CROSS JOIN history_sources s WHERE s.user_id=$2
                    AND NOT EXISTS(SELECT FROM observed_picks WHERE game_id=x.id AND user_id=$2)
                    ON CONFLICT DO NOTHING",&ids,user).execute(&pool).await?;
        assert!(Scans::default().fill(&pool, &provider).await?);
        assert!(!Scans::default().fill(&pool, &provider).await?);
        let pending = sqlx::query!(
            r#"SELECT l.puuid AS "account!", q.riot_id AS "id!"
        FROM history_queue q JOIN premier_links l USING(user_id)
        JOIN users u ON u.id=q.user_id AND u.enabled
        LEFT JOIN history_retries r USING(riot_id)
        WHERE retry_at IS NULL OR retry_at<=now()
        ORDER BY l.puuid"#
        )
        .fetch_all(&pool)
        .await?;
        assert_eq!(pending.len(), 2);
        assert!(
            pending
                .iter()
                .all(|row| ![provider.id, provider.second].contains(&row.id))
        );
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn sync_is_deduplicated_and_keeps_ranked_out_of_team_matches(
        pool: PgPool,
    ) -> Result<(), SyncError> {
        let provider = Fake {
            id: Uuid::new_v4(),
            account: Uuid::new_v4(),
            second: Uuid::new_v4(),
            fail_discovery: false,
            calls: AtomicUsize::new(0),
        };
        let user = Uuid::new_v4();
        sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,roles,enabled) VALUES($1,'A','AAA#tag','fixture',ARRAY['player'],true)",user).execute(&pool).await?;
        sqlx::query!(
            "INSERT INTO premier_links(user_id,puuid) VALUES($1,$2)",
            user,
            provider.account
        )
        .execute(&pool)
        .await?;
        assert!(!tick(&pool, &provider, &mut Scans::default()).await?);
        sqlx::query!("INSERT INTO history_sources(user_id) VALUES($1)", user)
            .execute(&pool)
            .await?;
        // Discovery fails for this source, but previously queued reports still run.
        let ids = vec![provider.id];
        sqlx::query!("INSERT INTO history_queue(riot_id,user_id)
                    SELECT x.id,s.user_id FROM unnest($1::uuid[]) x(id) CROSS JOIN history_sources s WHERE s.user_id=$2
                    AND NOT EXISTS(SELECT FROM observed_picks WHERE game_id=x.id AND user_id=$2)
                    ON CONFLICT DO NOTHING",&ids,user).execute(&pool).await?;
        let mut provider = provider;
        provider.fail_discovery = true;
        assert!(tick(&pool, &provider, &mut Scans::default()).await?);
        provider.fail_discovery = false;
        sqlx::query!("UPDATE history_sources SET next_poll=now()")
            .execute(&pool)
            .await?;
        tick(&pool, &provider, &mut Scans::default()).await?;
        assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
        let row=sqlx::query!(r#"SELECT won AS "won!",total AS "total!",(SELECT count(*) FROM matches) AS "team!" FROM history_evidence WHERE user_id=$1"#,user).fetch_one(&pool).await?;
        assert_eq!((row.won, row.total, row.team), (13, 20, 0));
        sqlx::query!("DELETE FROM history_sources WHERE user_id=$1", user)
            .execute(&pool)
            .await?;
        assert!(
            sqlx::query!("SELECT riot_id FROM history_evidence LIMIT 1")
                .fetch_optional(&pool)
                .await?
                .is_none()
        );
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn archive_resumes_past_a_known_page_and_finishes(pool: PgPool) -> Result<(), SyncError> {
        let provider = Fake {
            id: Uuid::new_v4(),
            account: Uuid::new_v4(),
            second: Uuid::new_v4(),
            fail_discovery: false,
            calls: AtomicUsize::new(0),
        };
        let user = Uuid::new_v4();
        sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,roles,enabled) VALUES($1,'A','AAA#tag','fixture',ARRAY['player'],true)",user).execute(&pool).await?;
        sqlx::query!(
            "INSERT INTO premier_links(user_id,puuid) VALUES($1,$2)",
            user,
            provider.account
        )
        .execute(&pool)
        .await?;
        sqlx::query!(
            "INSERT INTO history_sources(user_id,archive_page,next_poll)
             VALUES ($1,10,now()+interval '1 hour')",
            user
        )
        .execute(&pool)
        .await?;
        let ids = (1..=20).map(Uuid::from_u128).collect::<Vec<_>>();
        sqlx::query!("INSERT INTO history_queue(riot_id,user_id)
                    SELECT x.id,s.user_id FROM unnest($1::uuid[]) x(id) CROSS JOIN history_sources s WHERE s.user_id=$2
                    AND NOT EXISTS(SELECT FROM observed_picks WHERE game_id=x.id AND user_id=$2)
                    ON CONFLICT DO NOTHING",&ids,user).execute(&pool).await?;
        assert!(discover(&pool, &provider).await?);
        let cursor =
            sqlx::query!("UPDATE history_sources SET archive_at=now() RETURNING page,archive_page")
                .fetch_one(&pool)
                .await?;
        assert_eq!((cursor.page, cursor.archive_page), (1, Some(11)));
        assert!(discover(&pool, &provider).await?);
        assert!(!discover(&pool, &provider).await?);
        let row = sqlx::query!(
            "SELECT archive_page,(SELECT count(*) FROM history_queue) AS jobs FROM history_sources"
        )
        .fetch_one(&pool)
        .await?;
        assert_eq!((row.archive_page, row.jobs), (None, Some(21)));
        Ok(())
    }
}
