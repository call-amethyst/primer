use serde::{Deserialize, Serialize};
use sqlx::prelude::Type;
use strum::EnumIter;
use utoipa::ToSchema;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    EnumIter,
    Type,
    strum::EnumString,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[sqlx(type_name = "game_map", rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(ascii_case_insensitive)]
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
    // The existing PostgreSQL enum predates the NOT_PLAYED API spelling.
    #[sqlx(rename = "NOTPLAYED")]
    NotPlayed,
}

#[cfg(test)]
mod tests {
    use super::Rank;
    use sqlx::PgPool;
    use strum::IntoEnumIterator;

    #[sqlx::test(migrations = "./migrations")]
    async fn ranks_round_trip_through_postgres(pool: PgPool) -> Result<(), sqlx::Error> {
        for rank in Rank::iter() {
            let stored: Rank = sqlx::query_scalar!(r#"SELECT $1::agent_rank AS "rank!""#, rank)
                .fetch_one(&pool)
                .await?;
            assert_eq!(stored, rank);
        }
        Ok(())
    }
}
