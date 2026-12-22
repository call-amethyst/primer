use std::{collections::HashMap, time::Duration};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

use super::{Henrik, Named, SyncError};
use crate::premier::schedule::{Window, WindowKind};

#[derive(Deserialize)]
struct Team {
    id: Uuid,
    placement: Placement,
}

#[derive(Deserialize)]
struct Placement {
    conference: String,
}

#[derive(Deserialize)]
struct Season {
    ends_at: DateTime<Utc>,
    events: Option<Vec<Event>>,
    scheduled_events: Option<Vec<Slot>>,
}

#[derive(Deserialize)]
struct Event {
    id: Uuid,
    #[serde(rename = "type")]
    kind: EventType,
    map_selection: Option<Selection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum EventType {
    #[serde(alias = "PRACTICE")]
    Scrim,
    League,
    #[serde(alias = "PLAYOFF")]
    Tournament,
    #[serde(other)]
    Other,
}

impl EventType {
    const fn kind(&self) -> Option<WindowKind> {
        match self {
            Self::Scrim => Some(WindowKind::Practice),
            Self::League => Some(WindowKind::Normal),
            Self::Tournament => Some(WindowKind::Playoff),
            Self::Other => None,
        }
    }
}

#[derive(Deserialize)]
struct Selection {
    maps: Vec<Named>,
}

#[derive(Deserialize)]
struct Slot {
    event_id: Uuid,
    conference: String,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
}

impl Henrik {
    pub(super) async fn calendar(&self, id: Uuid) -> Result<Vec<Window>, SyncError> {
        let team: Team = self.get(&format!("v1/premier/{id}")).await?;
        let conference = team.conference(id)?;
        tokio::time::sleep(Duration::from_secs(3)).await;
        self.get::<Vec<Season>>(&format!("v1/premier/seasons/{}", self.region))
            .await
            .and_then(|seasons| windows(seasons, conference, Utc::now()))
    }
}

impl Team {
    fn conference(&self, expected: Uuid) -> Result<&str, SyncError> {
        let name = self.placement.conference.trim();
        (self.id == expected && !name.is_empty())
            .then_some(name)
            .ok_or(SyncError::Format)
    }
}

fn windows(
    seasons: Vec<Season>,
    conference: &str,
    now: DateTime<Utc>,
) -> Result<Vec<Window>, SyncError> {
    if seasons.is_empty() {
        return Err(SyncError::Format);
    }
    let mut result = Vec::new();
    for season in seasons.into_iter().filter(|s| s.ends_at > now) {
        let definitions = season.events.ok_or(SyncError::Format)?;
        let slots = season.scheduled_events.ok_or(SyncError::Format)?;
        let events: HashMap<_, _> = definitions.iter().map(|event| (event.id, event)).collect();
        if events.len() != definitions.len() {
            return Err(SyncError::Format);
        }
        for slot in slots
            .into_iter()
            .filter(|slot| slot.starts_at > now && slot.conference.eq_ignore_ascii_case(conference))
        {
            let event = events.get(&slot.event_id).ok_or(SyncError::Format)?;
            let Some(kind) = event.kind.kind() else {
                continue;
            };
            if event.id.is_nil() || slot.ends_at <= slot.starts_at {
                return Err(SyncError::Format);
            }
            let map = event.map_selection.as_ref().and_then(|selection| {
                match selection.maps.as_slice() {
                    [map] => map.name.parse().ok(),
                    _ => None,
                }
            });
            result.push(Window {
                event: event.id,
                starts: slot.starts_at,
                ends: slot.ends_at,
                kind,
                map,
            });
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{premier::henrik::decode, valorant::Map};
    use serde_json::json;

    #[test]
    fn incomplete_snapshot_cannot_cancel_windows() {
        let now = Utc::now();
        let season = Season {
            ends_at: now
                .checked_add_days(chrono::Days::new(1))
                .expect("future date"),
            events: Some(Vec::new()),
            scheduled_events: None,
        };
        assert!(windows(vec![season], "EU_WEST", now).is_err());
    }

    #[test]
    fn only_our_conference_and_future_slots() {
        let id = Uuid::new_v4();
        let team: Team = serde_json::from_value(json!({
            "id": id, "placement": {"conference": "EU_WEST"}
        }))
        .expect("team");
        assert!(team.conference(Uuid::new_v4()).is_err());
        let conference = team.conference(id).expect("our team");
        let now = Utc::now();
        let later = now
            .checked_add_days(chrono::Days::new(1))
            .expect("future date");
        let end = now
            .checked_add_days(chrono::Days::new(2))
            .expect("future date");
        for (label, kind) in [
            ("SCRIM", WindowKind::Practice),
            ("PRACTICE", WindowKind::Practice),
            ("LEAGUE", WindowKind::Normal),
            ("TOURNAMENT", WindowKind::Playoff),
        ] {
            let event = Uuid::new_v4();
            let slot = |name: &str, start| {
                json!({
                    "conference":name,"event_id":event,"starts_at":start,"ends_at":end
                })
            };
            let body = json!({"status":200,"data":[{
                "ends_at":end,
                "events":[{"id":event,"type":label,"map_selection":{"maps":[{"name":"Bind"}]}}],
                "scheduled_events":[slot("EU_WEST",now),slot("EU_TURKEY",later),slot("eu_west",later)]
            }]});
            let rows = decode(body.to_string().as_bytes())
                .and_then(|seasons| windows(seasons, conference, now))
                .expect("valid season");
            assert_eq!(rows.len(), 1);
            let row = rows.first().expect("our window");
            assert_eq!(row.map, Some(Map::Bind));
            assert_eq!(row.kind, kind);
            assert_eq!(row.event, event);
            assert_eq!(row.starts, later);
        }
    }
}
