use std::{
    collections::HashSet,
    io::Write,
    process::{Command, Stdio},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, de::DeserializeOwned};
use uuid::Uuid;

use super::{Candidate, Failure, Player, PremierProvider, Report, Stage};
use crate::valorant::Map;

pub(super) struct Henrik {
    region: String,
    key: String,
}

impl Henrik {
    pub(super) fn new(region: String, key: String) -> Result<Self, String> {
        let region = region.trim().to_ascii_lowercase();
        if !matches!(region.as_str(), "eu" | "na" | "ap" | "kr" | "latam" | "br") {
            return Err("Invalid PRIMER_PREMIER_REGION".into());
        }
        if key.is_empty() || !key.bytes().all(|c| c.is_ascii_graphic()) {
            return Err("Missing or invalid HENRIK_API_KEY".into());
        }
        Ok(Self { region, key })
    }

    async fn get<T: DeserializeOwned + Send + 'static>(&self, path: String) -> Result<T, Failure> {
        let key = self.key.clone();
        tokio::task::spawn_blocking(move || {
            // Read the header on stdin. Keep credentials out of argv, URLs and logs.
            let mut child = Command::new("curl")
                .env_remove("HENRIK_API_KEY")
                .args([
                    "--disable", "--silent", "--proto", "=https", "--connect-timeout", "5",
                    "--max-time", "25", "--max-filesize", "16777216", "--header", "@-",
                    "--write-out", "%{http_code}",
                ])
                .arg(format!("https://api.henrikdev.xyz/valorant/{path}"))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|_| Failure::Transport)?;
            let sent = child.stdin.take().is_some_and(|mut stdin| {
                writeln!(stdin, "Authorization: {key}").is_ok()
            });
            let output = child.wait_with_output().map_err(|_| Failure::Transport)?;
            if !sent || !output.status.success() {
                return Err(Failure::Transport);
            }
            let len = output.stdout.len().checked_sub(3).ok_or(Failure::Format)?;
            let (body, status) = output.stdout.split_at(len);
            let code = std::str::from_utf8(status)
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .ok_or(Failure::Format)?;
            if code != 200 {
                return Err(Failure::Http(code));
            }
            decode(body)
        })
        .await
        .map_err(|_| Failure::Transport)?
    }
}

#[derive(Deserialize)]
struct Envelope<T> {
    status: u16,
    data: T,
}

fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, Failure> {
    let response: Envelope<T> = serde_json::from_slice(body).map_err(|_| Failure::Format)?;
    if response.status != 200 {
        return Err(Failure::Http(response.status));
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
        playoffs.map(|id| Candidate { id, stage: Stage::Playoff })
            .chain(league.map(|id| Candidate { id, stage: Stage::League }))
            .collect()
    }
}

impl PremierProvider for Henrik {
    async fn history(&self, team: Uuid) -> Result<Vec<Candidate>, Failure> {
        let history: History = self.get(format!("v1/premier/{team}/history")).await?;
        Ok(history.candidates())
    }

    async fn report(&self, team: Uuid, id: Uuid) -> Result<Report, Failure> {
        let game: Game = self.get(format!("v4/match/{}/{id}", self.region)).await?;
        game.validate(team, id)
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
    id: String,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Side {
    team_id: String,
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
    team_id: String,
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

impl Game {
    fn validate(self, team: Uuid, id: Uuid) -> Result<Report, Failure> {
        let m = self.metadata;
        if !m.is_completed || m.match_id != id || id.is_nil() || team.is_nil()
            || !matches!(m.queue.id.to_ascii_lowercase().as_str(),
                "premier" | "premier-season" | "premier-tournament" | "premier-playoff")
        {
            return Err(Failure::Excluded);
        }
        let [a, b] = self.teams;
        let belongs = |s: &Side| s.premier_roster.as_ref().is_some_and(|r| r.id == team);
        let (ours, theirs) = match (belongs(&a), belongs(&b)) {
            (true, false) => (a, b),
            (false, true) => (b, a),
            _ => return Err(Failure::Excluded),
        };
        let opponent = theirs.premier_roster.ok_or(Failure::Excluded)?;
        let won = ours.rounds.won;
        let lost = theirs.rounds.won;
        if opponent.id.is_nil() || opponent.name.trim().is_empty()
            || ours.team_id.is_empty() || theirs.team_id.is_empty() || ours.team_id == theirs.team_id
            || won != theirs.rounds.lost || lost != ours.rounds.lost
            || won < 0 || lost < 0 || won.max(lost) == 0 || m.game_length_in_ms <= 0
            || ours.won != (won > lost) || theirs.won != (lost > won)
        {
            return Err(Failure::Format);
        }
        let map: Map = serde_json::from_value(m.map.name.to_ascii_uppercase().into())
            .map_err(|_| Failure::Format)?;
        let mut players = Vec::new();
        let mut seen = HashSet::new();
        for entry in self.players {
            if entry.puuid.is_nil() || !seen.insert(entry.puuid)
                || entry.agent.name.trim().is_empty()
                || (entry.team_id != ours.team_id && entry.team_id != theirs.team_id)
            {
                return Err(Failure::Format);
            }
            let stats = entry.stats;
            players.push(Player {
                puuid: entry.puuid,
                ours: entry.team_id == ours.team_id,
                agent: entry.agent.name,
                kills: stats.kills,
                deaths: stats.deaths,
                assists: stats.assists,
                score: stats.score,
                damage: stats.damage.dealt,
            });
        }
        if players.len() != 10 || players.iter().filter(|p| p.ours).count() != 5 {
            return Err(Failure::Format);
        }
        Ok(Report {
            id, team, opponent: opponent.name, map, started: m.started_at,
            duration_ms: m.game_length_in_ms, rounds_for: won, rounds_against: lost, players,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Failure, Game, History, Stage, decode};
    use serde_json::json;
    use sqlx::PgPool;
    use uuid::Uuid;

    fn fixture(team: Uuid, id: Uuid) -> Result<Game, Failure> {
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
                "game_length_in_ms":1800000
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
    fn history_preserves_stage() -> Result<(), Failure> {
        let league = Uuid::new_v4();
        let playoff = Uuid::new_v4();
        let history: History = decode(json!({"status":200,"data":{
            "league_matches":[{"id":league}],
            "tournament_matches":[{"matches":[playoff]}]
        }}).to_string().as_bytes())?;
        let games = history.candidates();
        assert_eq!(games.len(), 2);
        assert!(games.iter().any(|g| g.id == league && g.stage == Stage::League));
        assert!(games.iter().any(|g| g.id == playoff && g.stage == Stage::Playoff));
        Ok(())
    }

    #[test]
    fn only_completed_team_matches() -> Result<(), Failure> {
        let team = Uuid::new_v4();
        let id = Uuid::new_v4();
        let report = fixture(team, id)?.validate(team, id)?;
        assert_eq!((report.rounds_for, report.rounds_against), (13, 9));
        assert_eq!(report.opponent, "Visitors");
        assert!(report.players.iter().all(|p| (p.kills,p.deaths,p.assists) == (18,11,7)));
        assert!(fixture(team, id)?.validate(Uuid::new_v4(), id).is_err());
        assert!(fixture(team, id)?.validate(team, Uuid::new_v4()).is_err());
        for queue in ["competitive", "custom", "unrated", "premier-practice", ""] {
            let mut game = fixture(team, id)?;
            game.metadata.queue.id = queue.into();
            assert!(game.validate(team, id).is_err());
        }
        let mut game = fixture(team, id)?;
        game.metadata.is_completed = false;
        assert!(game.validate(team, id).is_err());
        let mut game = fixture(team, id)?;
        game.players.pop();
        assert!(game.validate(team, id).is_err());
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn atomic_import_preserves_archive(pool: PgPool) -> Result<(), Failure> {
        use crate::premier::{Candidate, store};
        let team = Uuid::new_v4();
        let id = Uuid::new_v4();
        let candidate = Candidate { id, stage: Stage::Playoff };
        let mut broken = fixture(team, id)?.validate(team, id)?;
        broken.players.last_mut().ok_or(Failure::Format)?.kills = -1;
        assert!(store(&pool, candidate, broken).await.is_err());
        assert!(store(&pool, candidate, fixture(team, id)?.validate(team, id)?).await?);
        sqlx::query("UPDATE matches SET archived=true WHERE riot_match_id=$1")
            .bind(id.to_string()).execute(&pool).await?;
        assert!(!store(&pool, candidate, fixture(team, id)?.validate(team, id)?).await?);
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM premier_scores s JOIN matches m ON m.id=s.match_id
             WHERE m.archived AND m.kind='playoff' AND m.riot_match_id=$1",
        ).bind(id.to_string()).fetch_one(&pool).await?;
        assert_eq!(count, 10);
        Ok(())
    }
}
