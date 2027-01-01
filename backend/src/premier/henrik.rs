mod calendar;
mod observations;

use std::{collections::HashSet, time::Duration};

use chrono::{DateTime, Utc};
use reqwest::{
    Client, StatusCode,
    header::{AUTHORIZATION, HeaderMap, HeaderValue},
    redirect::Policy,
};
use serde::{Deserialize, de::DeserializeOwned};
use uuid::Uuid;

use super::{Candidate, Player, PremierProvider, Report, Stage, SyncError};

const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq, strum::EnumString, strum::Display)]
#[strum(serialize_all = "lowercase", ascii_case_insensitive)]
enum Region {
    Eu,
    Na,
    Ap,
    Kr,
    Latam,
    Br,
}

pub struct Henrik {
    region: Region,
    client: Client,
}

impl Henrik {
    pub(crate) fn new(region: &str, key: &str) -> Result<Self, SyncError> {
        let region = region
            .trim()
            .parse()
            .map_err(|_| SyncError::InvalidRegion)?;
        if key.is_empty() || !key.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(SyncError::InvalidKey);
        }
        let mut token = HeaderValue::from_str(key).map_err(|_| SyncError::InvalidKey)?;
        token.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, token);
        let client = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .default_headers(headers)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(25))
            .build()?;
        Ok(Self { region, client })
    }

    pub(crate) fn configured() -> Result<Self, SyncError> {
        let region = std::env::var("PRIMER_PREMIER_REGION").unwrap_or_default();
        Self::new(
            if region.is_empty() { "eu" } else { &region },
            &std::env::var("HENRIK_API_KEY").unwrap_or_default(),
        )
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, SyncError> {
        // One budget for Premier, account lookups and historical jobs, even across clients.
        static GATE: tokio::sync::Mutex<Option<tokio::time::Instant>> =
            tokio::sync::Mutex::const_new(None);
        let mut gate = GATE.lock().await;
        if let Some(deadline) = *gate {
            tokio::time::sleep_until(deadline).await;
        }
        // Space starts across all clients, with 10 ms of margin for a rolling 30/minute limit.
        *gate = tokio::time::Instant::now().checked_add(Duration::from_millis(2010));
        let mut response = self
            .client
            .get(format!("https://api.henrikdev.xyz/valorant/{path}"))
            .send()
            .await?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let delay = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(61)
                .clamp(3, 86_400);
            *gate = tokio::time::Instant::now().checked_add(Duration::from_secs(delay));
        }
        drop(gate);
        if response.status() != StatusCode::OK {
            return Err(SyncError::Http(response.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if body.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
                return Err(SyncError::BodyTooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        decode(&body)
    }
}

#[derive(Deserialize)]
struct Envelope<T> {
    status: u16,
    data: T,
}

fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, SyncError> {
    let response: Envelope<T> = serde_json::from_slice(body)?;
    if response.status != 200 {
        return Err(SyncError::Http(response.status));
    }
    Ok(response.data)
}

#[derive(Deserialize)]
struct History {
    league_matches: Vec<League>,
    tournament_matches: Vec<Tournament>,
}

#[derive(Deserialize)]
struct League {
    id: Uuid,
}

#[derive(Deserialize)]
struct Tournament {
    matches: Vec<Uuid>,
}

impl History {
    fn candidates(self) -> Vec<Candidate> {
        let playoffs = self.tournament_matches.into_iter().flat_map(|t| t.matches);
        let league = self.league_matches.into_iter().map(|m| m.id);
        playoffs
            .map(|id| Candidate {
                id,
                stage: Stage::Playoff,
            })
            .chain(league.map(|id| Candidate {
                id,
                stage: Stage::League,
            }))
            .collect()
    }
}

impl PremierProvider for Henrik {
    async fn windows(&self, team: Uuid) -> Result<Vec<super::schedule::Window>, SyncError> {
        self.calendar(team).await
    }

    async fn history(&self, team: Uuid) -> Result<Vec<Candidate>, SyncError> {
        self.get::<History>(&format!("v1/premier/{team}/history"))
            .await
            .map(History::candidates)
    }

    async fn report(&self, team: Uuid, id: Uuid) -> Result<Report, SyncError> {
        let data = self
            .get::<serde_json::Value>(&format!("v4/match/{}/{id}", self.region))
            .await?;
        let mut report = serde_json::from_value::<Game>(data.clone())?.validate(team, id)?;
        // A missing event timeline never prevents importing a valid scoreboard.
        report.observation = observations::premier(data, team, id);
        Ok(report)
    }
}

#[derive(Deserialize)]
struct Game {
    metadata: Metadata,
    teams: [Side; 2],
    players: Vec<Entry>,
}

#[derive(Deserialize)]
struct Metadata {
    match_id: Uuid,
    queue: Queue,
    map: Named,
    started_at: DateTime<Utc>,
    game_length_in_ms: i64,
    is_completed: bool,
}

#[derive(Deserialize)]
struct Queue {
    #[serde(deserialize_with = "premier_queue")]
    id: Option<PremierQueue>,
}

#[derive(strum::EnumString)]
#[strum(ascii_case_insensitive)]
enum PremierQueue {
    #[strum(serialize = "premier")]
    Standard,
    #[strum(serialize = "premier-season")]
    Season,
    #[strum(serialize = "premier-tournament")]
    Tournament,
    #[strum(serialize = "premier-playoff")]
    Playoff,
}

// An unknown queue is an excluded match, not a malformed API response.
fn premier_queue<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PremierQueue>, D::Error> {
    String::deserialize(deserializer).map(|id| id.parse().ok())
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
enum TeamColor {
    #[serde(alias = "red", alias = "RED")]
    Red,
    #[serde(alias = "blue", alias = "BLUE")]
    Blue,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Side {
    team_id: TeamColor,
    premier_roster: Option<Roster>,
    rounds: Rounds,
    won: bool,
}

#[derive(Deserialize)]
struct Roster {
    id: Uuid,
    name: String,
}

#[derive(Deserialize)]
struct Rounds {
    won: i32,
    lost: i32,
}

#[derive(Deserialize)]
struct Entry {
    puuid: Uuid,
    team_id: TeamColor,
    agent: Named,
    stats: Stats,
}

#[derive(Deserialize)]
struct Stats {
    kills: i32,
    deaths: i32,
    assists: i32,
    score: i32,
    damage: Damage,
}

#[derive(Deserialize)]
struct Damage {
    dealt: i32,
}

impl Entry {
    fn into_player(self, ours: TeamColor) -> Result<Player, SyncError> {
        if self.puuid.is_nil() || self.agent.name.trim().is_empty() {
            return Err(SyncError::Format);
        }
        Ok(Player {
            puuid: self.puuid,
            ours: self.team_id == ours,
            agent: self.agent.name,
            kills: self.stats.kills,
            deaths: self.stats.deaths,
            assists: self.stats.assists,
            score: self.stats.score,
            damage: self.stats.damage.dealt,
        })
    }
}

impl Game {
    fn validate(self, team: Uuid, id: Uuid) -> Result<Report, SyncError> {
        let m = self.metadata;
        if !m.is_completed
            || m.match_id != id
            || id.is_nil()
            || team.is_nil()
            || m.queue.id.is_none()
        {
            return Err(SyncError::Excluded);
        }
        let [a, b] = self.teams;
        let belongs = |s: &Side| s.premier_roster.as_ref().is_some_and(|r| r.id == team);
        let (ours, theirs) = match (belongs(&a), belongs(&b)) {
            (true, false) => (a, b),
            (false, true) => (b, a),
            _ => return Err(SyncError::Excluded),
        };
        let opponent = theirs.premier_roster.ok_or(SyncError::Excluded)?;
        let won = ours.rounds.won;
        let lost = theirs.rounds.won;
        if opponent.id.is_nil()
            || opponent.name.trim().is_empty()
            || ours.team_id == theirs.team_id
            || won != theirs.rounds.lost
            || lost != ours.rounds.lost
            || won < 0
            || lost < 0
            || won.max(lost) == 0
            || m.game_length_in_ms <= 0
            || ours.won != (won > lost)
            || theirs.won != (lost > won)
        {
            return Err(SyncError::Format);
        }
        let map = m.map.name.parse().map_err(|_| SyncError::Format)?;
        let mut seen = HashSet::new();
        let players = self
            .players
            .into_iter()
            .map(|entry| {
                if !seen.insert(entry.puuid) {
                    return Err(SyncError::Format);
                }
                entry.into_player(ours.team_id)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if players.len() != 10 || players.iter().filter(|p| p.ours).count() != 5 {
            return Err(SyncError::Format);
        }
        Ok(Report {
            observation: None,
            id,
            team,
            opponent: opponent.name,
            map,
            started: m.started_at,
            duration_ms: m.game_length_in_ms,
            rounds_for: won,
            rounds_against: lost,
            players,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Game, History, Stage, SyncError, decode};
    use serde_json::json;
    use sqlx::PgPool;
    use uuid::Uuid;

    fn fixture(team: Uuid, id: Uuid) -> Result<Game, SyncError> {
        let players: Vec<_> = (0..10).map(|i| json!({
            "team_id": if i < 5 { "Blue" } else { "Red" },
            "agent": {"name": "Jett"},
            "puuid": Uuid::new_v4(),
            "stats": {"kills":18,"deaths":11,"assists":7,"score":4400,"damage":{"dealt":3300}}
        })).collect();
        let data = json!({
            "metadata": {
                "match_id":id, "queue":{"id":"premier"}, "is_completed":true,
                "started_at":"2026-12-01T10:00:00Z","map":{"name":"Bind"},
                "game_length_in_ms":1_800_000
            },
            "teams":[
                {"team_id":"Red","premier_roster":{"id":Uuid::new_v4(),"name":"Visitors"},
                 "rounds":{"won":9,"lost":13},"won":false},
                {"team_id":"Blue","premier_roster":{"id":team,"name":"Home"},
                 "rounds":{"won":13,"lost":9},"won":true}
            ],
            "players": players
        });
        decode(json!({"status":200,"data":data}).to_string().as_bytes())
    }

    #[test]
    fn rejects_invalid_credentials_and_regions() {
        for key in ["", "two words", "secret\r\nOther: value"] {
            assert!(super::Henrik::new("eu", key).is_err());
        }
        assert!(super::Henrik::new("../", "fixture").is_err());
    }

    #[test]
    fn provider_identifiers_are_checked() {
        let region = "EU".parse::<super::Region>().expect("valid region");
        assert_eq!(region.to_string(), "eu");
        assert!(serde_json::from_str::<super::TeamColor>(r#""Green""#).is_err());
        for id in [
            "Premier",
            "PREMIER-SEASON",
            "premier-tournament",
            "premier-playoff",
        ] {
            let queue: super::Queue = serde_json::from_value(json!({"id": id})).expect("queue");
            assert!(queue.id.is_some());
        }
    }

    #[test]
    fn history_preserves_stage() {
        let league = Uuid::new_v4();
        let playoff = Uuid::new_v4();
        let history: History = decode(
            json!({"status":200,"data":{
                "league_matches":[{"id":league}],
                "tournament_matches":[{"matches":[playoff]}]
            }})
            .to_string()
            .as_bytes(),
        )
        .expect("valid history fixture");
        let games = history.candidates();
        assert_eq!(games.len(), 2);
        assert!(
            games
                .iter()
                .any(|g| g.id == league && g.stage == Stage::League)
        );
        assert!(
            games
                .iter()
                .any(|g| g.id == playoff && g.stage == Stage::Playoff)
        );
    }

    #[test]
    fn rejects_duplicate_players_and_unbalanced_sides() {
        let team = Uuid::new_v4();
        let id = Uuid::new_v4();
        let mut game = fixture(team, id).expect("valid match fixture");
        let first = game.players.first().expect("first player").puuid;
        game.players.last_mut().expect("last player").puuid = first;
        assert!(matches!(game.validate(team, id), Err(SyncError::Format)));

        let mut game = fixture(team, id).expect("valid match fixture");
        game.players.first_mut().expect("first player").team_id = super::TeamColor::Red;
        assert!(matches!(game.validate(team, id), Err(SyncError::Format)));
    }

    #[test]
    fn only_completed_team_matches() {
        let team = Uuid::new_v4();
        let id = Uuid::new_v4();
        let report = fixture(team, id)
            .expect("valid match fixture")
            .validate(team, id)
            .expect("valid team result");
        assert_eq!((report.rounds_for, report.rounds_against), (13, 9));
        assert_eq!(report.opponent, "Visitors");
        assert!(
            report
                .players
                .iter()
                .all(|p| (p.kills, p.deaths, p.assists) == (18, 11, 7))
        );
        assert!(
            fixture(team, id)
                .expect("valid match fixture")
                .validate(Uuid::new_v4(), id)
                .is_err()
        );
        assert!(
            fixture(team, id)
                .expect("valid match fixture")
                .validate(team, Uuid::new_v4())
                .is_err()
        );
        for queue in ["competitive", "custom", "unrated", "premier-practice", ""] {
            let mut game = fixture(team, id).expect("valid match fixture");
            game.metadata.queue = serde_json::from_value(json!({"id":queue})).expect("queue");
            assert!(game.validate(team, id).is_err());
        }
        let mut game = fixture(team, id).expect("valid match fixture");
        game.metadata.is_completed = false;
        assert!(game.validate(team, id).is_err());
        let mut game = fixture(team, id).expect("valid match fixture");
        game.players.pop();
        assert!(game.validate(team, id).is_err());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn atomic_import_preserves_archive(pool: PgPool) -> Result<(), SyncError> {
        use crate::premier::{Candidate, repository::store};
        let team = Uuid::new_v4();
        let id = Uuid::new_v4();
        let candidate = Candidate {
            id,
            stage: Stage::Playoff,
        };
        let mut broken = fixture(team, id)?.validate(team, id)?;
        broken.players.last_mut().ok_or(SyncError::Format)?.kills = -1;
        assert!(store(&pool, candidate, broken).await.is_err());
        assert!(store(&pool, candidate, fixture(team, id)?.validate(team, id)?).await?);
        sqlx::query!(
            "UPDATE matches SET archived=true WHERE riot_match_id=$1",
            id.to_string(),
        )
        .execute(&pool)
        .await?;
        assert!(!store(&pool, candidate, fixture(team, id)?.validate(team, id)?).await?);
        let count: i64 = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM premier_scores s JOIN matches m ON m.id=s.match_id
             WHERE m.archived AND m.kind='playoff' AND m.riot_match_id=$1"#,
            id.to_string(),
        )
        .fetch_one(&pool)
        .await?;
        assert_eq!(count, 10);
        Ok(())
    }
}
