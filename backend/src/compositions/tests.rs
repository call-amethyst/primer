use super::{
    model::{Choice, Player, Rating, Request, Skill, Strategy},
    repository, solver,
};
use crate::valorant::{Agent, Map, Rank};
use uuid::Uuid;

fn fixture() -> (Request, Vec<Choice>) {
    let choices = [
        Agent::Jett,
        Agent::Sova,
        Agent::Omen,
        Agent::Killjoy,
        Agent::Reyna,
    ]
    .map(|agent| Choice {
        user_id: Uuid::new_v4(),
        agent,
        rank: Some(Rank::Main),
        games: 0,
        experience: 50,
    });
    let players = choices
        .iter()
        .map(|p| Player {
            user_id: p.user_id,
            lock: None,
        })
        .collect();
    (
        Request {
            map: Map::Bind,
            players,
            strategy: Strategy::defaults(Map::Bind),
            bans: vec![],
            allow_average: false,
            allow_unrated: false,
            allow_bad: false,
            event_id: None,
        },
        choices.to_vec(),
    )
}

#[test]
fn comfort_and_utility() {
    let (mut request, mut choices) = fixture();
    request.strategy.roles = super::tactics::limits();
    let last = *choices.last().expect("fifth");
    choices.push(Choice {
        agent: Agent::Astra,
        rank: Some(Rank::Good),
        ..last
    });
    let ratings = [Rating {
        agent: Agent::Astra,
        skill: Skill::Smoke,
        value: 100,
        baseline: 100,
        samples: 0,
    }];
    let run = |r: &Request| solver::generate(r, &choices, &ratings, &solver::Pairs::new());
    let results = run(&request).results;
    assert_eq!(results.len(), 2);
    assert!(
        results
            .first()
            .expect("best")
            .picks
            .iter()
            .any(|p| p.agent == Agent::Astra)
    );
    request
        .strategy
        .rules
        .iter_mut()
        .find(|r| r.skill == Skill::Smoke)
        .expect("smoke")
        .specialist = 90;
    request.bans.push(Agent::Astra);
    assert!(run(&request).results.is_empty());
    request.players.pop();
    assert!(!request.valid());
}

#[sqlx::test(migrations = "./migrations")]
async fn global_fallback(pool: sqlx::PgPool) -> Result<(), crate::error::Error> {
    let (request, choices) = fixture();
    for c in &choices {
        sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,enabled) VALUES($1,$2::text,$2::text,'test',true)",c.user_id,c.user_id.to_string()).execute(&pool).await?;
        sqlx::query!(
            "INSERT INTO global_rankings(user_id,agent,rank) VALUES($1,$2,'MAIN')",
            c.user_id,
            c.agent
        )
        .execute(&pool)
        .await?;
    }
    let ratings = repository::ratings(&pool, request.map).await?;
    let pairs = repository::pairs(&pool, request.map).await?;
    let pool_choices = repository::choices(&pool, &request).await?;
    assert_eq!(
        solver::generate(&request, &pool_choices, &ratings, &pairs)
            .results
            .len(),
        1
    );
    sqlx::query!("INSERT INTO rankings(user_id,map,agent,rank) SELECT user_id,'BIND',agent,'NOTPLAYED' FROM global_rankings").execute(&pool).await?;
    let pool_choices = repository::choices(&pool, &request).await?;
    assert!(
        solver::generate(&request, &pool_choices, &ratings, &pairs)
            .results
            .is_empty()
    );
    Ok(())
}

#[test]
fn locks_and_exclusions() {
    let (mut req, mut choices) = fixture();
    for player in &mut req.players {
        player.lock = Some(Agent::Sova);
    }
    assert!(!req.valid());
    for player in &mut req.players {
        player.lock = None;
    }
    let run = |r: &Request, c: &[Choice]| solver::generate(r, c, &[], &solver::Pairs::new());
    choices.first_mut().expect("player").rank = None;
    assert!(run(&req, &choices).results.is_empty());
    req.allow_unrated = true;
    assert_eq!(run(&req, &choices).results.len(), 1);
    choices.first_mut().expect("player").rank = Some(Rank::NotPlayed);
    req.allow_bad = true;
    assert!(run(&req, &choices).results.is_empty());
}

#[sqlx::test(migrations = "./migrations")]
async fn observed_utility(pool: sqlx::PgPool) -> Result<(), crate::error::Error> {
    use crate::{
        app::app_state,
        auth::extractor::{AuthenticatedUser, Identity},
    };
    use axum::{Json, extract::State};
    let id = sqlx::query_scalar!(
        "INSERT INTO users(name,riot_name,password_hash,roles,enabled)
         VALUES('Coach','Coach','test',ARRAY['coach'],true) RETURNING id"
    )
    .fetch_one(&pool)
    .await?;
    let game = sqlx::query_scalar!(
        "INSERT INTO matches(kind,map,opponent,played_at,riot_match_id,premier_team_id,rounds_for,rounds_against,duration_ms)
         VALUES('normal','BIND','Team',now(),'fixture',gen_random_uuid(),13,9,1800000) RETURNING id"
    ).fetch_one(&pool).await?;
    sqlx::query!(
        "INSERT INTO premier_scores(match_id,slot,ours,user_id,agent,kills,deaths,assists,score,damage)
         VALUES($1,1,true,$2,'KAY/O',0,0,0,0,0),($1,2,true,NULL,'Jett',0,0,0,0,0),($1,3,false,NULL,'Omen',0,0,0,0,0)",game,id
    ).execute(&pool).await?;
    let history = repository::pairs(&pool, Map::Bind).await?;
    assert_eq!(history.len(), 1);
    assert!(
        history
            .values()
            .any(|r| r.games == 1 && r.wins == 1 && r.losses == 0)
    );
    assert!(repository::pairs(&pool, Map::Haven).await?.is_empty());
    let state = app_state(pool.clone());
    for value in [90, 40] {
        let actor = AuthenticatedUser(Identity {
            id,
            name: String::new(),
            riot_name: String::new(),
        });
        let input = super::Edit {
            agent: Agent::KAYO,
            skill: Skill::Flash,
            value,
            match_id: Some(game),
        };
        super::edit(actor, State(state.clone()), Json(input)).await?;
    }
    for (map, expected) in [(Map::Bind, (80, 1)), (Map::Haven, (100, 0))] {
        let ratings = repository::ratings(&pool, map).await?;
        let row = ratings
            .iter()
            .find(|r| r.agent == Agent::KAYO && r.skill == Skill::Flash)
            .ok_or(crate::error::Error::Internal)?;
        assert_eq!((row.value, row.samples), expected);
    }
    Ok(())
}

#[test]
fn roles_and_duos() {
    use super::tactics::{Duo, Record, Role};
    let (mut req, mut choices) = fixture();
    let last = *choices.last().expect("player");
    for agent in [Agent::Astra, Agent::Waylay] {
        choices.push(Choice { agent, ..last });
    }
    let mut pairs = solver::Pairs::new();
    let run =
        |r: &Request, history: &solver::Pairs| solver::generate(r, &choices, &[], history).results;
    let top =
        |r: &Request, history: &solver::Pairs| run(r, history).into_iter().next().expect("result");
    assert_eq!(run(&req, &pairs).len(), 2);
    assert_eq!(top(&req, &pairs).bonus, 5);
    req.strategy.duos.push(Duo {
        first: Agent::Waylay,
        second: Agent::Jett,
        bonus: 1,
    });
    assert!(!req.valid());
    req.strategy.duos.clear();
    assert!(req.valid());
    pairs.insert(
        (Agent::Jett, Agent::Waylay),
        Record {
            games: 6,
            wins: 6,
            losses: 0,
        },
    );
    pairs.insert(
        (Agent::Reyna, Agent::Jett),
        Record {
            games: 6,
            wins: 0,
            losses: 6,
        },
    );
    assert!(
        top(&req, &pairs)
            .picks
            .iter()
            .any(|c| c.agent == Agent::Waylay)
    );
    for rule in &mut req.strategy.roles {
        if rule.role == Role::Controller {
            rule.max = 2;
        }
        if rule.role == Role::Duelist {
            rule.max = 1;
        }
    }
    assert_eq!(run(&req, &pairs).len(), 1);
    assert!(
        top(&req, &pairs)
            .picks
            .iter()
            .any(|c| c.agent == Agent::Astra)
    );
}

#[test]
fn legacy_strategy() {
    let mut json = serde_json::to_value(Strategy::defaults(Map::Bind)).expect("strategy");
    let fields = json.as_object_mut().expect("object");
    fields.remove("roles");
    fields.remove("duos");
    fields
        .get_mut("weights")
        .and_then(serde_json::Value::as_object_mut)
        .expect("weights")
        .remove("performance");
    let legacy: Strategy = serde_json::from_value(json).expect("old preset");
    assert!(legacy.valid());
    assert_eq!(legacy.weights.performance, 0);
    assert!(legacy.duos.is_empty());
    assert!(legacy.roles.iter().all(|r| r.min == 0 && r.max == 5));
}
