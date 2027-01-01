//! Refit team priorities from completed five-agent compositions on this map.
use super::model::{Rating, Skill, Strategy};
use crate::valorant::Agent;
use serde::Serialize;
use std::collections::HashMap;
use utoipa::ToSchema;

pub struct Game {
    pub agents: Vec<Agent>,
    pub won: bool,
}

#[derive(Default, Serialize, ToSchema)]
pub struct Tuning {
    pub ranked_samples: usize,
    pub ranked_validated: bool,
    pub wins: u32,
    pub losses: u32,
    pub changes: Vec<Change>,
}

#[derive(Serialize, ToSchema)]
pub struct Change {
    pub skill: Skill,
    pub percent: i32,
}

impl Tuning {
    pub fn priority(&self, skill: Skill, base: u16) -> u32 {
        let delta = self
            .changes
            .iter()
            .find(|c| c.skill == skill)
            .map_or(0, |c| c.percent);
        u32::from(base).saturating_mul(100_i32.saturating_add(delta).unsigned_abs())
    }
}

// Compare average target coverage in wins and losses. Shrink the difference
// toward zero by four games in the smaller group. No variation means no signal.
fn adjustment(wins: u32, losses: u32, positive: u32, negative: u32) -> i32 {
    let n = wins.min(losses);
    let gap = i64::from(positive.checked_div(wins).unwrap_or_default())
        .saturating_sub(i64::from(negative.checked_div(losses).unwrap_or_default()));
    let scaled = gap
        .saturating_mul(i64::from(n))
        .checked_div(i64::from(n).saturating_add(4))
        .unwrap_or_default();
    i32::try_from(scaled.clamp(-40, 40)).unwrap_or_default()
}

pub fn fit(strategy: &Strategy, ratings: &[Rating], games: &[Game]) -> Tuning {
    let mut tuning = Tuning::default();
    for g in games {
        if g.won {
            tuning.wins = tuning.wins.saturating_add(1);
        } else {
            tuning.losses = tuning.losses.saturating_add(1);
        }
    }
    if !strategy.auto_tune || tuning.wins.min(tuning.losses) == 0 {
        return tuning;
    }
    let values: HashMap<_, _> = ratings
        .iter()
        .map(|r| ((r.agent, r.skill), u32::from(r.value.unsigned_abs())))
        .collect();
    for rule in strategy.rules.iter().filter(|r| r.priority > 0) {
        let mut positive = 0_u32;
        let mut negative = 0_u32;
        let target = u32::from(rule.target);
        for game in games {
            let total = game
                .agents
                .iter()
                .filter_map(|a| values.get(&(*a, rule.skill)))
                .sum::<u32>();
            let coverage = total
                .min(target)
                .saturating_mul(100)
                .checked_div(target)
                .unwrap_or_default();
            if game.won {
                positive = positive.saturating_add(coverage);
            } else {
                negative = negative.saturating_add(coverage);
            }
        }
        let percent = adjustment(tuning.wins, tuning.losses, positive, negative);
        if percent != 0 {
            tuning.changes.push(Change {
                skill: rule.skill,
                percent,
            });
        }
    }
    tuning
}
