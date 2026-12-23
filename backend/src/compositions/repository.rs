use super::{
    model::{Choice, Preset, Rating, Request, Skill, Strategy},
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

pub async fn choices(pool: &PgPool, input: &Request) -> Result<Vec<Choice>, Error> {
    let ids = input.players.iter().map(|p| p.user_id).collect::<Vec<_>>();
    let rows = sqlx::query_as!(
        Choice,
        r#"WITH history AS (
   SELECT user_id, agent, count(*) AS games,
     sum((CASE WHEN map=$1 THEN 2 ELSE 1 END) *
         (CASE WHEN played_at>now()-interval '90 days' THEN 2 ELSE 1 END)) AS units
   FROM team_agent_history WHERE user_id=ANY($2) GROUP BY user_id,agent)
   SELECT u.id AS user_id, a.agent AS "agent!", coalesce(r.rank,g.rank) AS "rank?: Rank",
          coalesce(h.games,0) AS "games!",
          (50+round(50.0*coalesce(h.units,0)/(10+coalesce(h.units,0))))::integer AS "experience!"
   FROM users u CROSS JOIN unnest(enum_range(NULL::agent)) a(agent)
   LEFT JOIN rankings r ON r.user_id=u.id AND r.agent=a.agent AND r.map=$1
   LEFT JOIN global_rankings g ON g.user_id=u.id AND g.agent=a.agent
   LEFT JOIN history h ON h.user_id=u.id AND h.agent=a.agent
   WHERE u.enabled AND u.id=ANY($2) AND ($3::uuid IS NULL OR EXISTS(
     SELECT 1 FROM upcoming_events e JOIN attendance t ON t.event_id=e.id
     WHERE e.id=$3 AND (e.map IS NULL OR e.map=$1) AND t.user_id=u.id AND t.status='available'))
   ORDER BY u.id,a.agent"#,
        input.map,
        &ids,
        input.event_id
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
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                ((r.one, r.first), (r.two, r.second)),
                Record {
                    games: u32::try_from(r.games).unwrap_or_default(),
                    wins: u32::try_from(r.wins).unwrap_or_default(),
                    losses: u32::try_from(r.losses).unwrap_or_default(),
                },
            )
        })
        .collect())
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
