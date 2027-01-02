//! Competitive observations are separate from the team's match list.
mod api;
mod repository;
mod worker;
use crate::{premier::SyncError, valorant::Map};
pub use api::router;
use chrono::{DateTime, Utc};
pub use repository::insert;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
pub use worker::run;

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
pub struct Batch {
    pub count: usize,
    pub ids: Vec<Uuid>,
    pub games: Vec<(Uuid, Game)>,
}

pub trait Provider: Sync {
    fn batch(
        &self,
        account: Uuid,
        start: usize,
    ) -> impl Future<Output = Result<Batch, SyncError>> + Send;
    fn competitive(
        &self,
        account: Uuid,
        page: i32,
    ) -> impl Future<Output = Result<Vec<Uuid>, SyncError>> + Send;
    fn game(
        &self,
        id: Uuid,
        team: Option<Uuid>,
    ) -> impl Future<Output = Result<Game, SyncError>> + Send;
    fn resolve(
        &self,
        name: &str,
        tag: &str,
    ) -> impl Future<Output = Result<Uuid, SyncError>> + Send;
}
