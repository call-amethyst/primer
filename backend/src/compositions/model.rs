use super::tactics::{self, Duo, Evidence, Limit, Role};
use crate::valorant::{Agent, Map, Rank};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use strum::IntoEnumIterator;
use utoipa::ToSchema;
use uuid::Uuid;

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
    sqlx::Type,
    strum::EnumIter,
    strum::AsRefStr,
)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Skill {
    Info,
    Control,
    Stall,
    Damage,
    Entry,
    Flash,
    Debuff,
    Buff,
    Pull,
    Smoke,
    Flank,
    Molly,
    Reveal,
    Heal,
    Stun,
    Suppression,
    Lineup,
    Deafen,
}

#[derive(Serialize, ToSchema)]
pub struct Rating {
    pub agent: Agent,
    pub skill: Skill,
    pub baseline: i16,
    pub value: i16,
    pub samples: i64,
}

#[derive(Serialize, Deserialize, ToSchema, Clone)]
pub struct Rule {
    pub skill: Skill,
    pub minimum: u16,
    pub target: u16,
    pub priority: u16,
    pub specialist: u16,
}
#[derive(Serialize, Deserialize, ToSchema, Clone)]
pub struct Weights {
    pub comfort: u16,
    pub coverage: u16,
    pub experience: u16,
    pub familiarity: u16,
    #[serde(default)]
    pub performance: u16,
}
#[derive(Serialize, Deserialize, ToSchema, Clone)]
pub struct Strategy {
    #[serde(default = "enabled")]
    pub auto_tune: bool,
    pub rules: Vec<Rule>,
    pub weights: Weights,
    #[serde(default = "tactics::limits")]
    pub roles: Vec<Limit>,
    #[serde(default)]
    pub duos: Vec<Duo>,
    #[serde(default)]
    pub excluded: Vec<Agent>,
}
const fn enabled() -> bool {
    true
}
impl Strategy {
    pub fn defaults(map: Map) -> Self {
        let rules = Skill::iter()
            .map(|skill| {
                let (primary, secondary) = match map {
                    Map::Bind => (Skill::Stall, Skill::Flash),
                    Map::Split => (Skill::Entry, Skill::Stun),
                    Map::Haven => (Skill::Info, Skill::Flank),
                    Map::Lotus => (Skill::Control, Skill::Entry),
                    Map::Breeze => (Skill::Reveal, Skill::Smoke),
                    Map::Icebox => (Skill::Stall, Skill::Reveal),
                    Map::Ascent => (Skill::Info, Skill::Flash),
                    Map::Fracture => (Skill::Stun, Skill::Entry),
                    Map::Pearl => (Skill::Smoke, Skill::Info),
                    Map::Sunset => (Skill::Flash, Skill::Control),
                    Map::Abyss => (Skill::Reveal, Skill::Entry),
                    Map::Corrode => (Skill::Control, Skill::Flash),
                    Map::Summit => (Skill::Entry, Skill::Info),
                };
                let (priority, target) = if skill == primary {
                    (10, 175)
                } else if skill == secondary {
                    (6, 125)
                } else if skill == Skill::Smoke {
                    (2, 100)
                } else {
                    (0, 100)
                };
                Rule {
                    skill,
                    minimum: 0,
                    target,
                    priority,
                    specialist: 0,
                }
            })
            .collect();
        Self {
            auto_tune: true,
            rules,
            roles: tactics::limits()
                .into_iter()
                .map(|mut l| {
                    l.min = u8::from(matches!(l.role, Role::Controller | Role::Duelist));
                    l.max = if l.role == Role::Controller { 1 } else { 2 };
                    l
                })
                .collect(),
            duos: Vec::new(),
            excluded: Vec::new(),
            weights: Weights {
                comfort: 15,
                coverage: 50,
                experience: 10,
                familiarity: 5,
                performance: 20,
            },
        }
    }
    pub fn valid(&self) -> bool {
        let w = &self.weights;
        let mut seen = HashSet::new();
        tactics::valid(&self.roles, &self.duos)
            && self.excluded.iter().collect::<HashSet<_>>().len() == self.excluded.len()
            && w.comfort > 0
            && [
                w.comfort,
                w.coverage,
                w.experience,
                w.familiarity,
                w.performance,
            ]
            .iter()
            .all(|v| *v <= 100)
            && self.rules.len() == Skill::iter().len()
            && self.rules.iter().all(|r| {
                seen.insert(r.skill)
                    && r.priority <= 10
                    && r.target <= 500
                    && r.target > 0
                    && r.minimum <= r.target
                    && r.specialist <= 100
                    && r.specialist <= r.target
            })
    }
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct Preset {
    pub name: String,
    pub strategy: Strategy,
}

#[derive(Clone, Copy, Serialize, Deserialize, ToSchema)]
pub struct Player {
    pub user_id: Uuid,
    pub lock: Option<Agent>,
}
#[derive(Deserialize, ToSchema)]
pub struct Request {
    pub map: Map,
    pub players: Vec<Player>,
    pub strategy: Strategy,
    #[serde(default)]
    pub bans: Vec<Agent>,
    #[serde(default)]
    pub allow_average: bool,
    #[serde(default)]
    pub allow_unrated: bool,
    #[serde(default)]
    pub allow_bad: bool,
    pub event_id: Option<Uuid>,
}
pub const fn map_exclusions(map: Map) -> &'static [Agent] {
    match map {
        Map::Breeze => &[Agent::Miks],
        _ => &[],
    }
}

impl Request {
    pub fn valid(&self) -> bool {
        let mut people = HashSet::new();
        let mut taken = HashSet::new();
        self.players.len() == 5
            && self.strategy.valid()
            && self.bans.iter().all(|a| taken.insert(*a))
            && self
                .players
                .iter()
                .all(|p| people.insert(p.user_id) && p.lock.is_none_or(|a| taken.insert(a)))
    }
}
#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, Debug)]
pub struct Pick {
    pub user_id: Uuid,
    pub agent: Agent,
}
#[derive(Serialize, ToSchema, Clone, Copy, Debug)]
pub struct Choice {
    pub user_id: Uuid,
    pub agent: Agent,
    pub rank: Option<Rank>,
    pub games: i64,
    pub experience: i32,
}
#[derive(Serialize, ToSchema)]
pub struct Coverage {
    pub skill: Skill,
    pub total: u32,
    pub target: u16,
}
#[derive(Serialize, ToSchema)]
pub struct ResultRow {
    pub model_points: Option<i8>,
    pub picks: Vec<Choice>,
    pub score: u32,
    pub comfort: u32,
    pub coverage: u32,
    pub experience: u32,
    pub familiarity: u32,
    pub performance: u32,
    pub bonus: u32,
    pub evidence: Vec<Evidence>,
    pub breakdown: Vec<Coverage>,
}
#[derive(Serialize, ToSchema)]
pub struct Suggestions {
    pub estimator: Option<super::trained::Estimator>,
    pub tuning: super::tuning::Tuning,
    pub results: Vec<ResultRow>,
    pub missing: Vec<Uuid>,
}
