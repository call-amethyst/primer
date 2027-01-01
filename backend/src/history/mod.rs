//! Competitive observations are separate from the team's match list.
mod repository;
use crate::valorant::Map;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
pub use repository::insert;

pub struct Game {
    pub map: Map,
    pub started: DateTime<Utc>,
    pub red_ours: Option<bool>,
    pub players: Vec<Player>,
    pub rounds: Vec<Round>,
}
pub struct Player {
    pub account: Uuid,
    pub red: bool,
    pub agent: String,
}
pub struct Round {
    pub red_won: bool,
    pub outcome: String,
    pub site: Option<String>,
    pub events: Vec<Elimination>,
}
#[derive(Serialize, Deserialize, ToSchema)]
pub struct Elimination {
    pub ms: u32,
    pub killer: String,
    pub victim: String,
    pub red: bool,
    pub weapon: Option<String>,
}
