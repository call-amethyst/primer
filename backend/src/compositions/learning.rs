//! Each match contributes one red-minus-blue observation. No round or player
//! from a validation match can enter the fit as a separate sample.
use super::{
    model::{Rating, Strategy},
    tuning::{Change, Tuning},
};
use crate::{
    error::Error,
    valorant::{Agent, Map},
};
use sqlx::PgPool;
use std::collections::HashMap;

pub struct Sample {
    red: Vec<Agent>,
    blue: Vec<Agent>,
    margin: f64,
    weight: f64,
}

pub async fn samples(pool: &PgPool, map: Map) -> Result<Vec<Sample>, Error> {
    // Resolve display names through the same normalization as the game importer.
    sqlx::query_as!(
        Sample,
        r#"
        WITH roster AS (
          SELECT e.*,a.agent AS pick
          FROM history_evidence e
          JOIN unnest(enum_range(NULL::agent)) a(agent)
            ON replace(a.agent::text,'_','')=e.agent
          WHERE e.map=$1 AND e.played_at<=now()
        )
        SELECT array_agg(pick ORDER BY pick) FILTER(WHERE red) AS "red!: Vec<Agent>",
               array_agg(pick ORDER BY pick) FILTER(WHERE NOT red) AS "blue!: Vec<Agent>",
               (max(won) FILTER(WHERE red)*2.0/max(total)-1)::float8 AS "margin!",
               history_weight(played_at) AS "weight!"
        FROM roster GROUP BY riot_id,played_at
        HAVING count(*)=10 AND count(*) FILTER(WHERE red)=5
        ORDER BY played_at,riot_id"#,
        map
    )
    .fetch_all(pool)
    .await
    .map_err(Error::from)
}

struct Row {
    x: Vec<f64>,
    y: f64,
    weight: f64,
}

fn predict(row: &Row, beta: &[f64]) -> f64 {
    row.x.iter().zip(beta).map(|(x, b)| x * b).sum()
}

// Batch gradient descent on ridge loss. The trace bounds the largest
// eigenvalue, so this step size is safe even with correlated capabilities.
fn train(rows: &[Row], width: usize) -> Vec<f64> {
    let mut beta = vec![0.0; width];
    let trace = rows
        .iter()
        .map(|r| r.weight * r.x.iter().map(|v| v * v).sum::<f64>())
        .sum::<f64>();
    for _ in 0..40 {
        let mut gradient = beta.iter().map(|b| 8.0 * b).collect::<Vec<_>>();
        for row in rows {
            let residual = row.weight * (predict(row, &beta) - row.y);
            for (g, x) in gradient.iter_mut().zip(&row.x) {
                *g = residual.mul_add(*x, *g);
            }
        }
        for (b, g) in beta.iter_mut().zip(gradient) {
            *b -= g / (trace + 8.0);
        }
    }
    beta
}

fn validated(rows: &[Row], width: usize) -> Option<Vec<f64>> {
    if rows.len() < 40 {
        return None;
    }
    let (past, recent) = rows.split_at(rows.len().saturating_sub(rows.len() / 5));
    let beta = train(past, width);
    let loss = |r: &Row| (predict(r, &beta) - r.y).powi(2);
    let baseline = recent.iter().map(|r| r.y * r.y).sum::<f64>();
    (recent.iter().map(loss).sum::<f64>() < baseline * 0.98).then(|| train(rows, width))
}

pub fn adjust(tuning: &mut Tuning, strategy: &Strategy, ratings: &[Rating], games: &[Sample]) {
    if !strategy.auto_tune {
        return;
    }
    tuning.ranked_samples = games.len();
    let rules = strategy
        .rules
        .iter()
        .filter(|r| r.priority > 0 && r.target > 0)
        .collect::<Vec<_>>();
    let values = ratings
        .iter()
        .map(|r| ((r.agent, r.skill), f64::from(r.value)))
        .collect::<HashMap<_, _>>();
    let rows = games
        .iter()
        .map(|g| {
            let x = rules
                .iter()
                .map(|rule| {
                    let coverage = |side: &[Agent]| {
                        let sum = side
                            .iter()
                            .filter_map(|a| values.get(&(*a, rule.skill)))
                            .sum::<f64>();
                        (sum / f64::from(rule.target)).min(1.0)
                    };
                    coverage(&g.red) - coverage(&g.blue)
                })
                .collect();
            Row {
                x,
                y: g.margin,
                weight: g.weight,
            }
        })
        .collect::<Vec<_>>();
    let Some(beta) = validated(&rows, rules.len()) else {
        return;
    };
    tuning.ranked_validated = true;
    for (rule, b) in rules.into_iter().zip(beta) {
        let delta = (1_i32..=10)
            .rfind(|n| f64::from(*n) <= (b.abs() * 100.0).round())
            .unwrap_or_default();
        let delta = if b.is_sign_negative() {
            delta.saturating_neg()
        } else {
            delta
        };
        if delta == 0 {
            continue;
        }
        if let Some(old) = tuning.changes.iter_mut().find(|c| c.skill == rule.skill) {
            old.percent = old.percent.saturating_add(delta).clamp(-40, 40);
        } else {
            tuning.changes.push(Change {
                skill: rule.skill,
                percent: delta,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_evidence_outweighs_an_opposing_old_game() {
        let rows = [(-1.0, 0.25), (1.0, 1.0)].map(|(y, weight)| Row {
            x: vec![1.0],
            y,
            weight,
        });
        assert!(train(&rows, 1).first().is_some_and(|b| *b > 0.0));
    }

    #[test]
    fn refuses_sparse_or_reversed_history() {
        let mut rows = (0..40)
            .map(|_| Row {
                x: vec![1.0],
                y: 0.2,
                weight: 1.0,
            })
            .collect::<Vec<_>>();
        assert!(validated(&rows, 1).is_some());
        for r in rows.iter_mut().skip(32) {
            r.y = -0.2;
        }
        assert!(validated(&rows, 1).is_none());
        rows.truncate(39);
        assert!(validated(&rows, 1).is_none());
    }
}
