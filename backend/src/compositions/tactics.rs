use super::model::Choice;
use crate::valorant::Agent;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Debug)]
#[serde(rename_all = "lowercase")]
#[schema(as = AgentRole)]
pub enum Role {
    Controller,
    Duelist,
    Initiator,
    Sentinel,
}

pub const fn role(agent: Agent) -> Role {
    use Agent::{
        Astra, Breach, Brimstone, Chamber, Clove, Cypher, Deadlock, Fade, Gekko, Harbor, Hush, Iso,
        Jett, KAYO, Killjoy, Miks, Neon, Omen, Phoenix, Raze, Reyna, Sage, Skye, Sova, Tejo, Veto,
        Viper, Vyse, Waylay, Yoru,
    };
    match agent {
        Astra | Brimstone | Clove | Harbor | Miks | Omen | Viper => Role::Controller,
        Hush | Iso | Jett | Neon | Phoenix | Raze | Reyna | Waylay | Yoru => Role::Duelist,
        Breach | Fade | Gekko | KAYO | Skye | Sova | Tejo => Role::Initiator,
        Chamber | Cypher | Deadlock | Killjoy | Sage | Veto | Vyse => Role::Sentinel,
    }
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct Limit {
    pub role: Role,
    pub min: u8,
    pub max: u8,
}

pub fn limits() -> Vec<Limit> {
    [
        Role::Controller,
        Role::Duelist,
        Role::Initiator,
        Role::Sentinel,
    ]
    .map(|role| Limit {
        role,
        min: 0,
        max: 5,
    })
    .to_vec()
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct Duo {
    pub first_user: Uuid,
    pub second_user: Uuid,
    pub first: Agent,
    pub second: Agent,
    pub bonus: u8,
}

pub fn valid(limits: &[Limit], duos: &[Duo]) -> bool {
    let mut roles = HashSet::new();
    let mut seen = HashSet::new();
    limits.len() == 4
        && limits
            .iter()
            .all(|l| roles.insert(l.role) && l.min <= l.max && l.max <= 5)
        && limits.iter().map(|l| l.min).sum::<u8>() <= 5
        && limits.iter().map(|l| l.max).sum::<u8>() >= 5
        && duos.len() <= 30
        && duos.iter().all(|d| {
            let users = (
                d.first_user.min(d.second_user),
                d.first_user.max(d.second_user),
            );
            d.first_user != d.second_user
                && !d.first_user.is_nil()
                && !d.second_user.is_nil()
                && d.first != d.second
                && (1..=10).contains(&d.bonus)
                && !seen.contains(&(users, d.second, d.first))
                && seen.insert((users, d.first, d.second))
        })
}

pub fn fits(picks: &[Choice], limits: &[Limit]) -> bool {
    if !super::tactical::smoke_pair_valid(picks) {
        return false;
    }
    limits.iter().all(|l| {
        let n = picks.iter().filter(|p| role(p.agent) == l.role).count();
        (usize::from(l.min)..=usize::from(l.max)).contains(&n)
    })
}

#[derive(Clone, Copy, Default, Serialize, ToSchema)]
pub struct Record {
    pub ranked: u32,
    pub games: u32,
    pub wins: u32,
    pub losses: u32,
}

impl Record {
    // Half saturation at five team games or ten ranked games, regardless of outcome.
    fn familiarity(self) -> u32 {
        let units = u64::from(self.games)
            .saturating_mul(2)
            .saturating_add(u64::from(self.ranked));
        units
            .saturating_mul(1000)
            .checked_div(units.saturating_add(10))
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or_default()
    }

    // Four neutral games as a prior. Draws count half.
    fn performance(self) -> u32 {
        let draws = self
            .games
            .saturating_sub(self.wins)
            .saturating_sub(self.losses);
        self.wins
            .saturating_mul(100)
            .saturating_add(draws.saturating_mul(50))
            .saturating_add(200)
            .checked_div(self.games.saturating_add(4))
            .unwrap_or(50)
    }
}

pub type Assignment = (Uuid, Agent);
pub type Pairs = HashMap<(Assignment, Assignment), Record>;

#[derive(Serialize, ToSchema)]
pub struct Evidence {
    pub first_user: Uuid,
    pub second_user: Uuid,
    pub first: Agent,
    pub second: Agent,
    pub record: Record,
    pub bonus: u8,
}

#[derive(Default)]
pub struct Assessment {
    pub familiarity: u32,
    pub performance: u32,
    pub bonus: u32,
    pub evidence: Vec<Evidence>,
}

pub fn assess(picks: &[Choice], pairs: &Pairs, duos: &[Duo]) -> Assessment {
    let mut result = Assessment::default();
    let mut points = 0_u32;
    for (i, pick) in picks.iter().enumerate() {
        for other in picks.iter().take(i) {
            let first = pick.agent;
            let second = other.agent;
            let one = (pick.user_id, first);
            let two = (other.user_id, second);
            let record = pairs
                .get(&(one, two))
                .or_else(|| pairs.get(&(two, one)))
                .copied()
                .unwrap_or_default();
            let bonus = duos
                .iter()
                .find(|d| {
                    ((d.first_user, d.second_user) == (pick.user_id, other.user_id)
                        || (d.first_user, d.second_user) == (other.user_id, pick.user_id))
                        && ((d.first, d.second) == (first, second)
                            || (d.first, d.second) == (second, first))
                })
                .map_or(0, |d| d.bonus);
            result.bonus = result.bonus.saturating_add(u32::from(bonus)).min(10);
            result.familiarity = result.familiarity.saturating_add(record.familiarity());
            points = points.saturating_add(record.performance());
            if bonus > 0 || record.games > 0 || record.ranked > 0 {
                result.evidence.push(Evidence {
                    first_user: pick.user_id,
                    second_user: other.user_id,
                    first,
                    second,
                    record,
                    bonus,
                });
            }
        }
    }
    result.familiarity /= 100;
    // Each complete lineup contains ten unordered pairs.
    result.performance = points / 10;
    result
}
