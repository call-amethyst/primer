use serde::{Deserialize, Serialize};
use sqlx::prelude::Type;
use strum::EnumIter;
use utoipa::ToSchema;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, EnumIter, Type,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[sqlx(type_name = "game_map", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Map {
    Bind,
    Haven,
    Split,
    Ascent,
    Icebox,
    Breeze,
    Fracture,
    Pearl,
    Lotus,
    Sunset,
    Abyss,
    Corrode,
    Summit,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, EnumIter, Type,
)]
#[sqlx(type_name = "agent")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[sqlx(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Agent {
    Astra,
    Breach,
    Brimstone,
    Chamber,
    Clove,
    Cypher,
    Deadlock,
    Fade,
    Gekko,
    Harbor,
    Hush,
    Iso,
    Jett,
    KAYO,
    Killjoy,
    Miks,
    Neon,
    Omen,
    Phoenix,
    Raze,
    Reyna,
    Sage,
    Skye,
    Sova,
    Tejo,
    Veto,
    Viper,
    Vyse,
    Waylay,
    Yoru,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, EnumIter, Type,
)]
#[sqlx(type_name = "agent_rank")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[sqlx(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Rank {
    Main,
    Good,
    Average,
    Bad,
    NotPlayed,
}
