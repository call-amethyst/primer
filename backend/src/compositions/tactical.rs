//! Tactical jobs complement the four class limits used by existing strategies.
use super::model::Choice;
use crate::valorant::Agent;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TacticalRole {
    MovementDuelist,
    FighterDuelist,
    InfoInitiator,
    SupportInitiator,
    SupportController,
    FighterController,
    SlicerController,
    InfoSentinel,
    WallSentinel,
    FighterSentinel,
    Hybrid,
    // Reserved for agents without an assigned tactical job.
    Flex,
}

pub const fn classify(agent: Agent) -> TacticalRole {
    use Agent::{
        Astra, Breach, Brimstone, Chamber, Clove, Cypher, Deadlock, Fade, Gekko, Harbor, Hush, Iso,
        Jett, KAYO, Killjoy, Miks, Neon, Omen, Phoenix, Raze, Reyna, Sage, Skye, Sova, Tejo, Veto,
        Viper, Vyse, Waylay, Yoru,
    };
    match agent {
        Jett | Raze | Neon | Waylay => TacticalRole::MovementDuelist,
        Iso | Phoenix | Reyna => TacticalRole::FighterDuelist,
        Sova | Fade => TacticalRole::InfoInitiator,
        KAYO | Breach | Tejo => TacticalRole::SupportInitiator,
        Brimstone | Astra | Miks => TacticalRole::SupportController,
        Omen | Clove => TacticalRole::FighterController,
        Viper | Harbor => TacticalRole::SlicerController,
        Cypher | Killjoy => TacticalRole::InfoSentinel,
        Sage | Deadlock => TacticalRole::WallSentinel,
        Chamber | Veto => TacticalRole::FighterSentinel,
        Yoru | Skye | Gekko | Vyse => TacticalRole::Hybrid,
        Hush => TacticalRole::Flex,
    }
}

pub fn smoke_pair_valid(picks: &[Choice]) -> bool {
    use TacticalRole::{FighterController, SlicerController, SupportController};
    let mut jobs = picks.iter().map(|p| classify(p.agent));
    !jobs.clone().any(|job| job == SlicerController)
        || jobs.any(|job| matches!(job, SupportController | FighterController))
}

// Reward each job once, leaving the last slot flexible. Hybrids retain their
// agent-specific utility scores without automatically filling multiple jobs.
pub fn coverage(picks: &[Choice]) -> u32 {
    use TacticalRole::{
        InfoInitiator, InfoSentinel, MovementDuelist, SlicerController, SupportController,
        SupportInitiator,
    };
    picks
        .iter()
        .fold(0_u8, |mask, pick| {
            mask | match classify(pick.agent) {
                MovementDuelist => 1,
                InfoInitiator | InfoSentinel => 2,
                SupportInitiator | SupportController => 4,
                SlicerController => 8,
                _ => 0,
            }
        })
        .count_ones()
}
