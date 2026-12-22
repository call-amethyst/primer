use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

pub use crate::valorant::{Agent, Map, Rank};

#[derive(Debug, Serialize, ToSchema)]
pub struct Ranking {
    pub agent: Agent,
    pub rank: Rank,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateRankingRequest {
    pub agent: Agent,
    pub rank: Rank,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateRankingRequest {
    pub rank: Rank,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RankingsResponse {
    pub user_id: Uuid,
    pub rankings: Vec<Ranking>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReplaceRankingsRequest {
    pub rankings: Vec<CreateRankingRequest>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PatchRankingsRequest {
    #[serde(default)]
    pub upsert: Vec<CreateRankingRequest>,

    #[serde(default)]
    pub remove: Vec<Agent>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AgentsResponse {
    pub agents: Vec<Agent>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RanksResponse {
    pub ranks: Vec<Rank>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MapsResponse {
    pub maps: Vec<Map>,
}
