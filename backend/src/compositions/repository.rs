use super::{
    model::{Choice, Preset, Rating, Skill, Strategy},
    plan::Plan,
    tactics::{Pairs, Record},
};
use crate::{
    error::Error,
    valorant::{Agent, Map, Rank},
};
use sqlx::PgPool;

pub async fn ratings(pool: &PgPool, map: Map) -> Result<Vec<Rating>, Error> {
    // Two baseline observations keep single reviews from dominating.
    sqlx::query_as!(
        Rating,
        r#"SELECT b.agent,b.skill AS "skill: Skill", b.value AS baseline,
  round((2*b.value + coalesce(sum(r.value),0))::numeric / (2+count(r.value)))::smallint AS "value!",
  count(r.value) AS "samples!"
  FROM ability_baselines b
  LEFT JOIN (SELECT v.* FROM ability_reviews v JOIN matches m ON m.id=v.match_id
             WHERE m.map=$1 AND NOT m.archived) r USING(agent,skill)
  GROUP BY b.agent,b.skill ORDER BY b.agent,b.skill"#,
        map
    )
    .fetch_all(pool)
    .await
    .map_err(Error::from)
}

pub async fn choices(pool: &PgPool, plan: &Plan) -> Result<Vec<Choice>, Error> {
    let input = plan.request();
    let ids = input.players.iter().map(|p| p.user_id).collect::<Vec<_>>();
    // Give each competitive match one fractional outcome, irrespective of overtime.
    // Two map-specific observations per game, one elsewhere. Shrink toward an
    // even round split with eight neutral games (24 for the pooled map prior).
    let rows = sqlx::query_as!(
        Choice,
        r#"WITH history AS (
   SELECT user_id, agent, count(*) AS games,
     sum((CASE WHEN map=$1 THEN 2 ELSE 1 END) *
         (CASE WHEN played_at>now()-interval '90 days' THEN 2 ELSE 1 END)) AS units
   FROM team_agent_history WHERE user_id=ANY($2) GROUP BY user_id,agent),
   samples AS (
     SELECT user_id,agent,map, (won::numeric/total-0.5) AS margin,
       history_weight(played_at) AS recency,
       CASE WHEN map=$1 THEN 2 ELSE 1 END * history_weight(played_at) AS weight
     FROM history_evidence WHERE $4 AND played_at<=now()),
   personal AS (
     SELECT user_id,agent,count(*) AS games,
       sum(weight*margin)/(8+sum(weight)) AS signal
     FROM samples WHERE user_id=ANY($2) GROUP BY user_id,agent),
   pooled AS (
     SELECT agent,sum(recency*margin)/(24+sum(recency)) AS signal
     FROM samples WHERE map=$1 GROUP BY agent)
   SELECT u.id AS user_id, a.agent AS "agent!", coalesce(r.rank,g.rank) AS "rank?: Rank",
          coalesce(p.games,0) AS "competitive_games!",
          greatest(-20,least(20,round(100*coalesce(p.signal,0)+40*coalesce(m.signal,0))))::integer AS "history_delta!",
          coalesce(h.games,0) AS "games!",
          (50+round(50.0*coalesce(h.units,0)/(10+coalesce(h.units,0))))::integer AS "experience!"
   FROM users u CROSS JOIN unnest(enum_range(NULL::agent)) a(agent)
   LEFT JOIN rankings r ON r.user_id=u.id AND r.agent=a.agent AND r.map=$1
   LEFT JOIN global_rankings g ON g.user_id=u.id AND g.agent=a.agent
   LEFT JOIN personal p ON p.user_id=u.id AND p.agent=a.agent::text
   LEFT JOIN pooled m ON m.agent=a.agent::text
   LEFT JOIN history h ON h.user_id=u.id AND h.agent=a.agent
   WHERE u.enabled AND u.id=ANY($2) AND ($3::uuid IS NULL OR EXISTS(
     SELECT 1 FROM upcoming_events e
     WHERE e.id=$3 AND (e.map IS NULL OR e.map=$1)))
   ORDER BY u.id,a.agent"#,
        input.map,
        &ids,
        input.event_id,
        input.strategy.auto_tune
    )
    .fetch_all(pool)
    .await?;
    if ids.iter().any(|id| !rows.iter().any(|c| c.user_id == *id)) {
        return Err(Error::Conflict);
    }
    Ok(rows)
}

pub async fn pairs(pool: &PgPool, map: Map) -> Result<Pairs, Error> {
    let rows = sqlx::query!(
        r#"SELECT a.user_id AS "one!", b.user_id AS "two!", a.agent AS "first!: Agent",b.agent AS "second!: Agent",
 count(distinct a.match_id) AS "games!",
 count(distinct a.match_id) FILTER (WHERE m.rounds_for > m.rounds_against) AS "wins!",
 count(distinct a.match_id) FILTER (WHERE m.rounds_for < m.rounds_against) AS "losses!"
 FROM team_agent_history a JOIN team_agent_history b ON a.match_id=b.match_id AND a.agent<b.agent
 JOIN matches m ON m.id=a.match_id
 WHERE a.map=$1 AND a.user_id IS NOT NULL AND b.user_id IS NOT NULL AND m.rounds_for IS NOT NULL AND m.rounds_against IS NOT NULL GROUP BY a.user_id,b.user_id,a.agent,b.agent"#,
        map
    )
    .fetch_all(pool)
    .await?;
    let mut pairs: Pairs = rows
        .into_iter()
        .map(|r| {
            (
                ((r.one, r.first), (r.two, r.second)),
                Record {
                    ranked: 0,
                    games: u32::try_from(r.games).unwrap_or_default(),
                    wins: u32::try_from(r.wins).unwrap_or_default(),
                    losses: u32::try_from(r.losses).unwrap_or_default(),
                },
            )
        })
        .collect();

    let shared = sqlx::query!(
        r#"WITH picks AS (
    SELECT p.game_id, p.user_id, p.red, a.agent
    FROM observed_picks p
    JOIN observed_games g ON g.riot_id=p.game_id
    JOIN users u ON u.id=p.user_id AND u.enabled
    JOIN unnest(enum_range(NULL::agent)) a(agent)
        ON replace(a.agent::text,'_','')=p.agent
    WHERE g.match_id IS NULL AND g.map=$1 AND g.played_at<=now()
)
SELECT a.user_id AS "one!", b.user_id AS "two!",
       a.agent AS "first!: Agent", b.agent AS "second!: Agent",
       count(*) AS "games!"
FROM picks a JOIN picks b ON a.game_id=b.game_id AND a.red=b.red AND a.agent<b.agent
GROUP BY a.user_id,b.user_id,a.agent,b.agent"#,
        map
    )
    .fetch_all(pool)
    .await?;
    for row in shared {
        let key = ((row.one, row.first), (row.two, row.second));
        pairs.entry(key).or_default().ranked = u32::try_from(row.games).unwrap_or_default();
    }
    Ok(pairs)
}

pub async fn games(pool: &PgPool, map: Map) -> Result<Vec<super::tuning::Game>, Error> {
    sqlx::query_as!(
        super::tuning::Game,
        r#"SELECT array_agg(h.agent) AS "agents!: Vec<Agent>",
        (m.rounds_for > m.rounds_against) AS "won!"
        FROM team_agent_history h JOIN matches m ON m.id=h.match_id
        WHERE h.map=$1 AND m.rounds_for <> m.rounds_against
        GROUP BY m.id HAVING count(*)=5 AND count(DISTINCT h.agent)=5"#,
        map
    )
    .fetch_all(pool)
    .await
    .map_err(Error::from)
}

pub async fn presets(pool: &PgPool, map: Map) -> Result<Vec<Preset>, Error> {
    sqlx::query!(
        "SELECT name, settings::text AS settings FROM comp_strategies WHERE map=$1 ORDER BY name",
        map
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| {
        let mut settings: serde_json::Value =
            serde_json::from_str(&row.settings.ok_or(Error::Internal)?)
                .map_err(|_| Error::Internal)?;
        // Old agent-only bonuses must never apply to an arbitrary pair of users.
        if let Some(duos) = settings
            .get_mut("duos")
            .and_then(serde_json::Value::as_array_mut)
        {
            duos.retain(|d| d.get("first_user").is_some() && d.get("second_user").is_some());
        }
        let mut strategy: Strategy =
            serde_json::from_value(settings).map_err(|_| Error::Internal)?;
        for rule in Strategy::defaults(map).rules {
            if !strategy.rules.iter().any(|r| r.skill == rule.skill) {
                strategy.rules.push(rule);
            }
        }
        Ok(Preset {
            name: row.name,
            strategy,
        })
    })
    .collect()
}
