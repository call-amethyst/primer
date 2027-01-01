//! Frozen, bounded adjustment for each supported set of five agents.
//! Training runs offline. No model code or player data is loaded at runtime.
use super::model::Choice;
use crate::valorant::{Agent, Map};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use utoipa::ToSchema;

#[derive(Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Estimator {
    Logistic,
    Mlp,
}

#[derive(Deserialize)]
struct Export {
    version: u8,
    estimator: Estimator,
    maps: HashMap<Map, Table>,
}

#[derive(Deserialize)]
pub struct Table {
    agents: Vec<Agent>,
    offsets: Vec<i8>,
    held_out: u32,
}

fn choose(n: usize, k: usize) -> usize {
    (0..k).fold(1_usize, |acc, i| {
        acc.saturating_mul(n.saturating_sub(i))
            .checked_div(i.saturating_add(1))
            .unwrap_or_default()
    })
}

impl Table {
    fn valid(&self) -> bool {
        (5..=32).contains(&self.agents.len())
            && self.agents.iter().collect::<HashSet<_>>().len() == self.agents.len()
            && self.held_out >= 20
            && self.offsets.len() == choose(self.agents.len(), 5)
            && self.offsets.iter().all(|v| (-5..=5).contains(v))
    }

    pub fn offset(&self, picks: &[Choice]) -> Option<i8> {
        // Combinatorial number system. The exporter enumerates in colex order.
        let mut count = 0_usize;
        let mut index = 0_usize;
        for (i, agent) in self.agents.iter().enumerate() {
            if picks.iter().any(|pick| pick.agent == *agent) {
                count = count.saturating_add(1);
                index = index.saturating_add(choose(i, count));
            }
        }
        if count != 5 {
            return None;
        }
        self.offsets.get(index).copied()
    }
}

fn load() -> Option<Export> {
    let path = std::env::var_os("PRIMER_COMPOSITION_MODEL")?;
    if path.is_empty() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 16_777_216 {
        return None;
    }
    let model: Export = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    (model.version == 1 && model.maps.values().all(Table::valid)).then_some(model)
}

pub fn active(map: Map) -> Option<(Estimator, &'static Table)> {
    static EXPORT: OnceLock<Option<Export>> = OnceLock::new();
    let model = EXPORT.get_or_init(load).as_ref()?;
    Some((model.estimator, model.maps.get(&map)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn colex_offsets_are_order_independent_and_bounded() {
        let agents = vec![
            Agent::Jett,
            Agent::Sova,
            Agent::Omen,
            Agent::Sage,
            Agent::Raze,
            Agent::Astra,
        ];
        let mut table = Table {
            agents,
            offsets: vec![-3, -2, -1, 0, 1, 2],
            held_out: 20,
        };
        assert!(table.valid());
        for omitted in 0..6 {
            let picks: Vec<_> = table
                .agents
                .iter()
                .enumerate()
                .rev()
                .filter(|(i, _)| *i != omitted)
                .map(|(_, a)| Choice {
                    agent: *a,
                    user_id: Uuid::nil(),
                    rank: None,
                    games: 0,
                    experience: 50,
                    competitive_games: 0,
                    history_delta: 0,
                })
                .collect();
            assert_eq!(
                table.offset(&picks),
                table.offsets.iter().rev().nth(omitted).copied()
            );
            assert_eq!(
                table.offset(&picks.into_iter().take(4).collect::<Vec<_>>()),
                None
            );
        }
        table.offsets.fill(6);
        assert!(!table.valid());
    }
}
