//! Keep player-specific assignments distinct until all applicable duo scores
//! are known. Stream the final player so the full search never accumulates.
use super::model::{Choice, Coverage, Rating, Request, ResultRow, Strategy, Suggestions};
use super::plan::Plan;
use super::tuning::{self, Game, Tuning};
use crate::valorant::{Agent, Rank};
use std::collections::{BTreeMap, HashMap};
use strum::IntoEnumIterator;

use super::tactics;
pub use super::tactics::Pairs;

// Rounded 100 × (tier / 4)² for tiers 0 through 4.
// Unrated sits halfway between Bad and Average before applying the curve.
const fn comfort(rank: Option<Rank>) -> u32 {
    match rank {
        Some(Rank::Main) => 100,
        Some(Rank::Good) => 56,
        Some(Rank::Average) => 25,
        None => 14,
        Some(Rank::Bad) => 6,
        Some(Rank::NotPlayed) => 0,
    }
}

const fn eligible(request: &Request, choice: &Choice) -> bool {
    match choice.rank {
        Some(Rank::Main | Rank::Good) => true,
        Some(Rank::Average) => request.allow_average,
        Some(Rank::Bad) => request.allow_bad,
        Some(Rank::NotPlayed) => false,
        None => request.allow_unrated,
    }
}

#[derive(Clone, Default)]
struct Partial {
    picks: Vec<Choice>,
    comfort: u32,
    experience: u32,
}

impl Partial {
    fn quality(&self, s: &Strategy) -> u32 {
        self.comfort
            .saturating_mul(u32::from(s.weights.comfort))
            .saturating_add(
                self.experience
                    .saturating_mul(u32::from(s.weights.experience)),
            )
    }
}

fn assignments(
    request: &Request,
    choices: &[Choice],
    pairs: &Pairs,
    mut visit: impl FnMut(Partial),
) -> Vec<uuid::Uuid> {
    let bits: HashMap<_, _> = Agent::iter()
        .zip((0..64).map(|i| 1_u64.wrapping_shl(i)))
        .collect();
    let mut sensitive = std::collections::HashSet::new();
    for &pair in pairs.keys() {
        sensitive.extend(<[_; 2]>::from(pair));
    }
    for duo in &request.strategy.duos {
        for user in [duo.first_user, duo.second_user] {
            sensitive.extend([(user, duo.first), (user, duo.second)]);
        }
    }
    let mut states = BTreeMap::from([((0_u64, 0_u128), Partial::default())]);
    let mut missing = Vec::new();
    for (index, player) in request.players.iter().enumerate() {
        let pool: Vec<_> = choices
            .iter()
            .filter(|c| {
                c.user_id == player.user_id
                    && !request.bans.contains(&c.agent)
                    && !request.strategy.excluded.contains(&c.agent)
                    && !super::model::map_exclusions(request.map).contains(&c.agent)
                    && player
                        .lock
                        .map_or_else(|| eligible(request, c), |agent| agent == c.agent)
            })
            .collect();
        if pool.is_empty() {
            missing.push(player.user_id);
        }
        let mut next = BTreeMap::new();
        for ((mask, signature), partial) in &states {
            for choice in &pool {
                let Some(bit) = bits.get(&choice.agent) else {
                    continue;
                };
                if mask & bit != 0 {
                    continue;
                }
                let points = comfort(choice.rank);
                // Adjust before pruning equivalent assignments. Preserve the configured weight.
                let mut pick = **choice;
                let base = pick.experience;
                if request.strategy.auto_tune {
                    pick.experience = base.saturating_add(pick.history_delta).clamp(0, 100);
                }
                pick.history_delta = pick.experience.saturating_sub(base);
                // Each slot records its agent ordinal only if the association affects a pair.
                let code = if sensitive.contains(&(player.user_id, choice.agent)) {
                    u128::from(bit.trailing_zeros()).saturating_add(1)
                } else {
                    0
                };
                let key = (mask | bit, signature.wrapping_shl(8) | code);
                let mut candidate = Partial {
                    comfort: partial.comfort.saturating_add(points),
                    experience: partial
                        .experience
                        .saturating_add(pick.experience.unsigned_abs()),
                    picks: Vec::new(),
                };
                if index == 4 {
                    candidate.picks.clone_from(&partial.picks);
                    candidate.picks.push(pick);
                    visit(candidate);
                    continue;
                }
                if next.get(&key).is_some_and(|existing: &Partial| {
                    existing.quality(&request.strategy) >= candidate.quality(&request.strategy)
                }) {
                    continue;
                }
                candidate.picks.clone_from(&partial.picks);
                candidate.picks.push(pick);
                next.insert(key, candidate);
            }
        }
        states = next;
    }
    missing
}

type Values = HashMap<(Agent, super::model::Skill), u32>;

fn evaluate(
    partial: Partial,
    s: &Strategy,
    values: &Values,
    pairs: &Pairs,
    tuning: &Tuning,
    table: Option<&super::trained::Table>,
) -> Option<(u32, ResultRow)> {
    if !tactics::fits(&partial.picks, &s.roles) {
        return None;
    }
    let mut points = 0_u32;
    let mut priorities = 0_u32;
    let mut breakdown = Vec::new();
    for rule in &s.rules {
        let mut total = 0_u32;
        let mut best = 0_u32;
        for p in &partial.picks {
            let value = values
                .get(&(p.agent, rule.skill))
                .copied()
                .unwrap_or_default();
            total = total.saturating_add(value);
            best = best.max(value);
        }
        if total < u32::from(rule.minimum) || best < u32::from(rule.specialist) {
            return None;
        }
        let target = u32::from(rule.target);
        let priority = tuning.priority(rule.skill, rule.priority);
        let fraction = total.min(target).saturating_mul(100).checked_div(target)?;
        points = points.saturating_add(priority.saturating_mul(fraction));
        priorities = priorities.saturating_add(priority);
        breakdown.push(Coverage {
            skill: rule.skill,
            total,
            target: rule.target,
        });
    }
    let coverage = points.checked_div(priorities).unwrap_or_default();
    let assessment = tactics::assess(&partial.picks, pairs, &s.duos);
    let w = &s.weights;
    let tactical = if priorities == 0 { 0 } else { w.coverage };
    let divisor = [
        w.comfort,
        tactical,
        w.experience,
        w.familiarity,
        w.performance,
    ]
    .into_iter()
    .map(u32::from)
    .sum::<u32>()
    .saturating_mul(5);
    let bonus = coverage
        .saturating_mul(u32::from(tactical))
        .saturating_add(
            assessment
                .performance
                .saturating_mul(u32::from(w.performance)),
        )
        .saturating_add(
            assessment
                .familiarity
                .saturating_mul(u32::from(w.familiarity)),
        );
    let raw = partial.quality(s).saturating_add(bonus.saturating_mul(5));
    let model_points = table.and_then(|model| model.offset(&partial.picks));
    let delta =
        i32::from(model_points.unwrap_or_default()).saturating_mul(i32::try_from(divisor).ok()?);
    let score = raw
        .saturating_add(assessment.bonus.saturating_mul(divisor))
        .saturating_add_signed(delta);
    Some((
        score,
        ResultRow {
            model_points,
            score: score.checked_div(divisor)?.min(100),
            comfort: partial.comfort / 5,
            experience: partial.experience / 5,
            coverage,
            familiarity: assessment.familiarity,
            performance: assessment.performance,
            bonus: assessment.bonus,
            evidence: assessment.evidence,
            breakdown,
            picks: partial.picks,
        },
    ))
}

type OrderKey = (u32, u32, u32, u32, u64);

// Prefer comfort, experience and tactical coverage on equal scores. Break ties per
// map and lineup rather than consistently favoring low agent enum ordinals.
fn ordering(map: crate::valorant::Map, score: u32, row: &ResultRow) -> OrderKey {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    map.hash(&mut hash);
    for pick in &row.picks {
        pick.agent.hash(&mut hash);
    }
    (
        score,
        row.comfort,
        row.experience,
        super::tactical::coverage(&row.picks),
        hash.finish(),
    )
}

pub fn generate(
    plan: &Plan,
    choices: &[Choice],
    ratings: &[Rating],
    pairs: &Pairs,
    games: &[Game],
    ranked: &[super::learning::Sample],
) -> Suggestions {
    let request = plan.request();
    let trained = request
        .strategy
        .auto_tune
        .then(|| super::trained::active(request.map))
        .flatten();
    let mut tuning = tuning::fit(&request.strategy, ratings, games);
    super::learning::adjust(&mut tuning, &request.strategy, ratings, ranked);
    let values = ratings
        .iter()
        .map(|r| {
            (
                (r.agent, r.skill),
                u32::try_from(r.value).unwrap_or_default(),
            )
        })
        .collect();
    let mut best = Vec::<(OrderKey, ResultRow)>::new();
    let missing = assignments(request, choices, pairs, |state| {
        let Some((score, row)) = evaluate(
            state,
            &request.strategy,
            &values,
            pairs,
            &tuning,
            trained.map(|(_, table)| table),
        ) else {
            return;
        };
        let key = ordering(request.map, score, &row);
        if best.len() == 5 && best.last().is_some_and(|b| b.0 >= key) {
            return;
        }
        if let Some(idx) = best.iter().position(|(_, other)| {
            other
                .picks
                .iter()
                .all(|a| row.picks.iter().any(|b| a.agent == b.agent))
        }) {
            if best.get(idx).is_some_and(|b| b.0 >= key) {
                return;
            }
            best.remove(idx);
        }
        best.push((key, row));
        best.sort_by_key(|r| std::cmp::Reverse(r.0));
        best.truncate(5);
    });
    Suggestions {
        estimator: trained.map(|(kind, _)| kind),
        tuning,
        results: best.into_iter().map(|(_, r)| r).collect(),
        missing,
    }
}
