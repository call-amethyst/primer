use super::{Game as Wire, Henrik, SyncError, TeamColor};
use crate::history::{Batch, Elimination, Game, Player, Provider, Round};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Deserialize)]
struct Account {
    puuid: Uuid,
}
#[derive(Deserialize)]
struct Report {
    #[serde(flatten)]
    wire: Wire,
    rounds: Vec<Value>,
    #[serde(default)]
    kills: Vec<Value>,
}

fn is_competitive(data: &Value) -> bool {
    data
        .pointer("/metadata/queue/id")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("competitive"))
}

fn competitive_report(data: Value, id: Uuid) -> Result<Game, SyncError> {
    if !is_competitive(&data) {
        return Err(SyncError::Excluded);
    }
    serde_json::from_value::<Report>(data)?.validate(id, None)
}

fn page(rows: Vec<Value>, account: Uuid) -> Batch {
    let count = rows.len();
    let mut ids = Vec::new();
    let games = rows
        .into_iter()
        .filter_map(|row| {
            let id: Uuid = row.pointer("/metadata/match_id")?.as_str()?.parse().ok()?;
            let belongs = row.get("players")?.as_array()?.iter().any(|player| {
                player
                    .get("puuid")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<Uuid>().ok())
                    == Some(account)
            });
            if id.is_nil() || !is_competitive(&row) || !belongs {
                return None;
            }
            // Even a summary can discover a job. The detail path checks membership again.
            ids.push(id);
            // A summary without the kill timeline must fall back to individual detail.
            row.get("kills")?.as_array()?;
            let game = competitive_report(row, id).ok()?;
            game.players
                .iter()
                .any(|p| p.account == account)
                .then_some((id, game))
        })
        .collect();
    Batch { count, ids, games }
}

impl Provider for Henrik {
    async fn batch(&self, account: Uuid, start: usize) -> Result<Batch, SyncError> {
        self.get::<Vec<Value>>(&format!(
            "v4/by-puuid/matches/{}/pc/{account}?mode=competitive&size=10&start={start}",
            self.region
        ))
        .await
        .map(|rows| page(rows, account))
    }

    async fn resolve(&self, name: &str, tag: &str) -> Result<Uuid, SyncError> {
        let mut url =
            reqwest::Url::parse("https://api.henrikdev.xyz/").map_err(|_| SyncError::Format)?;
        url.path_segments_mut()
            .map_err(|()| SyncError::Format)?
            .extend([name, tag]);
        self.get::<Account>(&format!("v2/account{}", url.path()))
            .await
            .map(|a| a.puuid)
    }

    async fn competitive(&self, account: Uuid, page: i32) -> Result<Vec<Uuid>, SyncError> {
        let rows = self
            .get::<Vec<Value>>(&format!(
                "v1/by-puuid/stored-matches/{}/{account}?mode=competitive&size=20&page={page}",
                self.region
            ))
            .await?;
        rows.iter()
            .map(|row| {
                let meta = row
                    .get("meta")
                    .or_else(|| row.get("metadata"))
                    .unwrap_or(row);
                ["id", "match_id", "matchid"]
                    .iter()
                    .find_map(|k| meta.get(k)?.as_str()?.parse::<Uuid>().ok())
                    .filter(|id| !id.is_nil())
                    .ok_or(SyncError::Format)
            })
            .collect()
    }

    async fn game(&self, id: Uuid, team: Option<Uuid>) -> Result<Game, SyncError> {
        let data = self
            .get::<Value>(&format!("v4/match/{}/{id}", self.region))
            .await?;
        if team.is_none() {
            return competitive_report(data, id);
        }
        serde_json::from_value::<Report>(data)?.validate(id, team)
    }
}

pub(super) fn premier(data: Value, team: Uuid, id: Uuid) -> Option<Game> {
    serde_json::from_value::<Report>(data)
        .ok()?
        .validate(id, Some(team))
        .ok()
}

fn label(value: &Value) -> Option<String> {
    value
        .as_str()
        .or_else(|| value.get("name")?.as_str())
        .filter(|s| s.len() <= 80)
        .map(str::to_owned)
}

fn elimination(k: &Value, players: &HashMap<Uuid, &Player>) -> Option<Elimination> {
    let lookup = |key: &str| {
        players
            .get(&k.get(key)?.get("puuid")?.as_str()?.parse::<Uuid>().ok()?)
            .copied()
    };
    let killer = lookup("killer")?;
    let victim = lookup("victim")?;
    if victim.red == killer.red {
        return None;
    }
    let time = [
        "time_in_round_in_ms",
        "round_time_in_ms",
        "time_in_round",
        "round_time",
    ]
    .iter()
    .find_map(|key| k.get(key)?.as_u64())?;
    Some(Elimination {
        ms: u32::try_from(time).ok()?,
        killer: killer.agent.clone(),
        victim: victim.agent.clone(),
        red: killer.red,
        weapon: k.get("weapon").and_then(label),
    })
}

fn roster(entries: Vec<super::Entry>) -> Result<Vec<Player>, SyncError> {
    let mut unique = HashSet::new();
    let mut players = Vec::new();
    for p in entries {
        let agent = p
            .agent
            .name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_uppercase();
        let red = p.team_id == TeamColor::Red;
        if p.puuid.is_nil()
            || agent.is_empty()
            || agent.len() > 40
            || !unique.insert((red, agent.clone()))
        {
            return Err(SyncError::Format);
        }
        players.push(Player {
            account: p.puuid,
            red,
            agent,
        });
    }
    Ok(players)
}

impl Report {
    fn validate(self, id: Uuid, team: Option<Uuid>) -> Result<Game, SyncError> {
        let meta = self.wire.metadata;
        if meta.match_id != id || !meta.is_completed || meta.started_at > chrono::Utc::now() {
            return Err(SyncError::Excluded);
        }
        let [a, b] = self.wire.teams;
        let (red, blue) = if a.team_id == TeamColor::Red {
            (a, b)
        } else {
            (b, a)
        };
        let red_ours = if let Some(team) = team {
            let ours = |s: &super::Side| s.premier_roster.as_ref().is_some_and(|r| r.id == team);
            if meta.queue.id.is_none() || ours(&red) == ours(&blue) {
                return Err(SyncError::Excluded);
            }
            Some(ours(&red))
        } else {
            None
        };
        if red.team_id == blue.team_id
            || (red.rounds.won, red.rounds.lost) != (blue.rounds.lost, blue.rounds.won)
            || self.rounds.is_empty()
            || self.rounds.len() > 200
        {
            return Err(SyncError::Format);
        }
        let players = roster(self.wire.players)?;
        let lookup = players
            .iter()
            .map(|p| (p.account, p))
            .collect::<HashMap<_, _>>();
        if players.len() != 10
            || lookup.len() != 10
            || players.iter().filter(|p| p.red).count() != 5
        {
            return Err(SyncError::Format);
        }
        let rounds = self
            .rounds
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let number = row
                    .get("id")
                    .or_else(|| row.get("round"))
                    .and_then(Value::as_u64)
                    .or_else(|| u64::try_from(index).ok());
                let winner = row
                    .get("winning_team")
                    .or_else(|| row.get("winner"))
                    .ok_or(SyncError::Format)?;
                let red_won =
                    serde_json::from_value::<TeamColor>(winner.clone())? == TeamColor::Red;
                let mut events = self
                    .kills
                    .iter()
                    .filter(|k| k.get("round").and_then(Value::as_u64) == number)
                    .filter_map(|k| elimination(k, &lookup))
                    .collect::<Vec<_>>();
                events.sort_by_key(|e| e.ms);
                Ok::<_, SyncError>(Round {
                    red_won,
                    outcome: row
                        .get("result")
                        .or_else(|| row.get("end_type"))
                        .and_then(label)
                        .unwrap_or_default(),
                    site: row.pointer("/plant/site").and_then(label),
                    events,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let wins = rounds.iter().filter(|r| r.red_won).count();
        if usize::try_from(red.rounds.won).ok() != Some(wins)
            || usize::try_from(blue.rounds.won).ok() != Some(rounds.len().saturating_sub(wins))
        {
            return Err(SyncError::Format);
        }
        Ok(Game {
            map: meta.map.name.parse().map_err(|_| SyncError::Format)?,
            started: meta.started_at,
            red_ours,
            players,
            rounds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_round_totals_and_anonymises_events() {
        let id = Uuid::new_v4();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let players: Vec<_> = (0..10)
            .map(|i| {
                json!({
                    "team_id":if i<5{"Red"}else{"Blue"},
                    "puuid":match i{0=>a,5=>b,_=>Uuid::new_v4()},
                    "agent":{"name":format!("Agent{i}")},
                    "stats":{"kills":1,"deaths":0,"assists":0,"score":100,"damage":{"dealt":100}}
                })
            })
            .collect();
        let mut data = json!({
          "metadata":{"match_id":id,"started_at":"2020-01-01T00:00:00Z","is_completed":true,"game_length_in_ms":120_000,
            "queue":{"id":"competitive"},"map":{"name":"Bind"}},
          "teams":[{"team_id":"Red","rounds":{"won":1,"lost":0},"won":true},
                   {"team_id":"Blue","rounds":{"won":0,"lost":1},"won":false}],
          "players":players,
          "rounds":[{"id":0,"winning_team":"Red","result":"Eliminated","plant":{"site":"A"}}],
          "kills":[{"round":0,"time_in_round_in_ms":3456,"killer":{"puuid":a},"victim":{"puuid":b}}]
        });
        let parse = |v: &Value| serde_json::from_value::<Report>(v.clone())?.validate(id, None);
        let mut wrong_queue = data.clone();
        *wrong_queue
            .pointer_mut("/metadata/queue/id")
            .expect("queue") = json!("unrated");
        let batch = page(vec![json!({}), wrong_queue, data.clone()], a);
        assert_eq!(batch.count, 3);
        assert_eq!(batch.games.len(), 1);
        assert_eq!(batch.ids, [id]);
        let mut summary = data.clone();
        summary.as_object_mut().expect("object").remove("kills");
        let sparse = page(vec![summary], a);
        assert_eq!(sparse.ids, [id]);
        assert!(sparse.games.is_empty());
        let unrelated = page(vec![data.clone()], Uuid::new_v4());
        assert!(unrelated.games.is_empty() && unrelated.ids.is_empty());
        let game = parse(&data).expect("fixture");
        let events =
            serde_json::to_string(&game.rounds.first().expect("round").events).expect("events");
        assert!(events.contains("AGENT0") && !events.contains(&a.to_string()));
        *data.pointer_mut("/rounds/0/winning_team").expect("team") = json!("Blue");
        assert!(parse(&data).is_err());
    }
}
