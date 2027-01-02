use super::{
    model::{Choice, Player, Rating, Request, Skill, Strategy},
    plan::Plan,
    repository, solver,
};
use crate::valorant::{Agent, Map, Rank};
use uuid::Uuid;

fn generate(
    request: &Request,
    choices: &[Choice],
    ratings: &[Rating],
    pairs: &solver::Pairs,
    games: &[super::tuning::Game],
) -> super::model::Suggestions {
    let plan = Plan::try_from(request.clone()).expect("valid fixture");
    solver::generate(&plan, choices, ratings, pairs, games, &[])
}

#[test]
fn only_complete_plans_can_be_saved() {
    let (mut request, choices) = fixture();
    let plan = Plan::try_from(request.clone()).expect("valid search");
    assert!(plan.into_locked().is_err());
    for (player, choice) in request.players.iter_mut().zip(choices) {
        player.lock = Some(choice.agent);
    }
    let plan = Plan::try_from(request.clone()).expect("all picks fixed");
    assert!(plan.into_locked().is_ok());
}

#[test]
fn plans_require_distinct_non_nil_players() {
    let (mut request, _) = fixture();
    let first = request.players.first().expect("player").user_id;
    request.players.last_mut().expect("player").user_id = first;
    assert!(Plan::try_from(request.clone()).is_err());
    request.players.last_mut().expect("player").user_id = Uuid::nil();
    assert!(Plan::try_from(request).is_err());
}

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
        competitive_games: 0,
        history_delta: 0,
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
    let run = |r: &Request| generate(r, &choices, &ratings, &solver::Pairs::new(), &[]);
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
    assert!(Plan::try_from(request).is_err());
}

#[sqlx::test(migrations = "./migrations")]
async fn plan_before_replies(pool: sqlx::PgPool) -> Result<(), crate::error::Error> {
    let (mut request, choices) = fixture();
    for c in &choices {
        sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,enabled) VALUES($1,$2::text,$2::text,'test',true)",c.user_id,c.user_id.to_string()).execute(&pool).await?;
    }
    let id = sqlx::query_scalar!(
        "INSERT INTO matches(kind,map,opponent,played_at)
             VALUES('scrim','BIND','Visitors',now()+interval '1 day') RETURNING id"
    )
    .fetch_one(&pool)
    .await?;
    request.event_id = Some(id);
    repository::choices(&pool, &Plan::try_from(request.clone())?).await?;

    request.map = Map::Breeze;
    assert!(matches!(
        repository::choices(&pool, &Plan::try_from(request.clone())?).await,
        Err(crate::error::Error::Conflict)
    ));
    Ok(())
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
    let pool_choices = repository::choices(&pool, &Plan::try_from(request.clone())?).await?;
    assert_eq!(
        generate(&request, &pool_choices, &ratings, &pairs, &[])
            .results
            .len(),
        1
    );
    sqlx::query!("INSERT INTO rankings(user_id,map,agent,rank) SELECT user_id,'BIND',agent,'NOTPLAYED' FROM global_rankings").execute(&pool).await?;
    let pool_choices = repository::choices(&pool, &Plan::try_from(request.clone())?).await?;
    assert!(
        generate(&request, &pool_choices, &ratings, &pairs, &[])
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
    assert!(Plan::try_from(req.clone()).is_err());
    for player in &mut req.players {
        player.lock = None;
    }
    let run = |r: &Request, c: &[Choice]| generate(r, c, &[], &solver::Pairs::new(), &[]);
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
    let teammate = sqlx::query_scalar!(
        "INSERT INTO users(name,riot_name,password_hash,roles,enabled)
         VALUES('Mate','Mate','test',ARRAY['player'],true) RETURNING id"
    )
    .fetch_one(&pool)
    .await?;
    let game = sqlx::query_scalar!(
        "INSERT INTO matches(kind,map,opponent,played_at,riot_match_id,premier_team_id,rounds_for,rounds_against,duration_ms)
         VALUES('normal','BIND','Team',now(),'fixture',gen_random_uuid(),13,9,1800000) RETURNING id"
    ).fetch_one(&pool).await?;
    sqlx::query!(
        "INSERT INTO premier_scores(match_id,slot,ours,user_id,agent,kills,deaths,assists,score,damage)
         VALUES($1,1,true,$2,'KAY/O',0,0,0,0,0),($1,2,true,$3,'Jett',0,0,0,0,0),($1,3,false,NULL,'Omen',0,0,0,0,0),
         ($1,4,true,NULL,'Sova',0,0,0,0,0),($1,5,true,NULL,'Omen',0,0,0,0,0),($1,6,true,NULL,'Raze',0,0,0,0,0)",game,id,teammate
    ).execute(&pool).await?;
    let games = repository::games(&pool, Map::Bind).await?;
    assert_eq!(games.len(), 1);
    assert!(games.first().is_some_and(|g| g.won && g.agents.len() == 5));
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
    let jett = choices.first().expect("first").user_id;
    req.strategy.duos.push(Duo {
        first_user: jett,
        second_user: last.user_id,
        first: Agent::Jett,
        second: Agent::Waylay,
        bonus: 5,
    });
    let mut pairs = solver::Pairs::new();
    let run =
        |r: &Request, history: &solver::Pairs| generate(r, &choices, &[], history, &[]).results;
    let top =
        |r: &Request, history: &solver::Pairs| run(r, history).into_iter().next().expect("result");
    assert_eq!(run(&req, &pairs).len(), 3);
    assert_eq!(top(&req, &pairs).bonus, 5);
    req.strategy.duos.push(Duo {
        first_user: last.user_id,
        second_user: jett,
        first: Agent::Waylay,
        second: Agent::Jett,
        bonus: 1,
    });
    assert!(Plan::try_from(req.clone()).is_err());
    req.strategy.duos.clear();
    assert!(Plan::try_from(req.clone()).is_ok());
    pairs.insert(
        ((jett, Agent::Jett), (last.user_id, Agent::Waylay)),
        Record {
            ranked: 0,
            games: 6,
            wins: 6,
            losses: 0,
        },
    );
    pairs.insert(
        ((last.user_id, Agent::Reyna), (jett, Agent::Jett)),
        Record {
            ranked: 0,
            games: 6,
            wins: 0,
            losses: 6,
        },
    );
    req.strategy.weights.performance = 20;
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

#[test]
fn prefer_a_main_and_average_over_two_good_picks() {
    let (mut request, mut choices) = fixture();
    request.allow_average = true;
    let a = *choices.first().expect("first");
    let b = choices.get_mut(1).expect("second");
    b.rank = Some(Rank::Average);
    let b = *b;
    choices.extend([
        Choice {
            agent: b.agent,
            rank: Some(Rank::Good),
            ..a
        },
        Choice {
            agent: a.agent,
            rank: Some(Rank::Good),
            ..b
        },
    ]);

    for _ in 0..2 {
        let result = generate(&request, &choices, &[], &solver::Pairs::new(), &[]);
        let best = result.results.first().expect("lineup");
        assert_eq!(best.comfort, 85);
        assert!(
            best.picks
                .iter()
                .any(|p| p.user_id == a.user_id && p.agent == a.agent)
        );
        request.players.reverse();
    }
}

#[test]
fn keep_player_assignments_until_duo_scoring() {
    let (mut req, mut choices) = fixture();
    let a = *choices.first().expect("first");
    let b = *choices.get(1).expect("second");
    let c = *choices.last().expect("last");
    choices.push(Choice {
        agent: b.agent,
        rank: Some(Rank::Good),
        ..a
    });
    choices.push(Choice {
        agent: a.agent,
        rank: Some(Rank::Good),
        ..b
    });
    req.strategy.duos.push(super::tactics::Duo {
        first_user: b.user_id,
        second_user: c.user_id,
        first: a.agent,
        second: c.agent,
        bonus: 5,
    });
    let run = |r: &Request| {
        generate(r, &choices, &[], &solver::Pairs::new(), &[])
            .results
            .into_iter()
            .next()
            .expect("lineup")
    };
    let result = run(&req);
    assert_eq!(result.bonus, 5);
    assert!(
        result
            .picks
            .iter()
            .any(|p| p.user_id == b.user_id && p.agent == a.agent)
    );
    req.players.first_mut().expect("first").lock = Some(a.agent);
    assert_eq!(run(&req).bonus, 0);
}

#[test]
fn auto_tuning_shrinks_small_samples_and_respects_disabled_rules() {
    use super::tuning::{Game, fit};
    let mut strategy = Strategy::defaults(Map::Bind);
    for rule in &mut strategy.rules {
        rule.priority = 5;
    }
    let ratings = [Rating {
        agent: Agent::Jett,
        skill: Skill::Entry,
        value: 100,
        baseline: 100,
        samples: 0,
    }];
    let games = [
        Game {
            agents: vec![Agent::Jett],
            won: true,
        },
        Game {
            agents: vec![Agent::Sova],
            won: false,
        },
    ];
    let tuned = fit(&strategy, &ratings, &games);
    assert_eq!(tuned.priority(Skill::Entry, 5), 600);
    assert_eq!(tuned.priority(Skill::Entry, 0), 0);
    assert!(fit(&strategy, &ratings, &[]).changes.is_empty());
    strategy.auto_tune = false;
    assert_eq!(
        fit(&strategy, &ratings, &games).priority(Skill::Entry, 5),
        500
    );
}

#[test]
fn past_compositions_change_the_recommendation() {
    use super::tuning::Game;
    let (mut req, mut choices) = fixture();
    for rule in &mut req.strategy.rules {
        rule.priority = 5;
    }
    let last = *choices.last().expect("last");
    choices.push(Choice {
        agent: Agent::Waylay,
        ..last
    });
    let rating = |agent, skill| Rating {
        agent,
        skill,
        value: 100,
        baseline: 100,
        samples: 0,
    };
    let ratings = [
        rating(Agent::Reyna, Skill::Info),
        rating(Agent::Waylay, Skill::Entry),
    ];
    let best = |winner, loser| {
        let game = |agent, won| Game {
            agents: vec![Agent::Omen, Agent::Jett, Agent::Sova, Agent::Killjoy, agent],
            won,
        };
        let games = [game(winner, true), game(loser, false)];
        generate(&req, &choices, &ratings, &solver::Pairs::new(), &games)
            .results
            .into_iter()
            .next()
            .expect("best")
            .picks
            .last()
            .expect("fifth")
            .agent
    };
    assert_eq!(best(Agent::Reyna, Agent::Waylay), Agent::Reyna);
    assert_eq!(best(Agent::Waylay, Agent::Reyna), Agent::Waylay);
}

#[test]
fn explicit_lock_overrides_only_the_rating() {
    let (mut req, mut choices) = fixture();
    let run = |r: &Request, c: &[Choice]| generate(r, c, &[], &solver::Pairs::new(), &[]);
    for rank in [
        None,
        Some(Rank::Bad),
        Some(Rank::Average),
        Some(Rank::NotPlayed),
    ] {
        choices.first_mut().expect("player").rank = rank;
        req.players.first_mut().expect("first").lock = None;
        assert!(run(&req, &choices).results.is_empty());
        req.players.first_mut().expect("first").lock = Some(Agent::Jett);
        assert_eq!(run(&req, &choices).results.len(), 1);
    }
    req.bans.push(Agent::Jett);
    assert!(Plan::try_from(req).is_err());
}

#[test]
fn map_and_strategy_exclusions_override_locks() {
    let (mut request, mut choices) = fixture();
    let controller = choices
        .iter_mut()
        .find(|c| c.agent == Agent::Omen)
        .expect("controller");
    controller.agent = Agent::Miks;
    let run = |r: &Request| generate(r, &choices, &[], &solver::Pairs::new(), &[]);
    assert_eq!(run(&request).results.len(), 1);
    request.map = Map::Breeze;
    request.strategy = Strategy::defaults(request.map);
    assert!(run(&request).results.is_empty());
    request.players.get_mut(2).expect("controller").lock = Some(Agent::Miks);
    assert!(run(&request).results.is_empty());
    request.map = Map::Bind;
    request.strategy.excluded.push(Agent::Miks);
    assert!(run(&request).results.is_empty());
    assert_eq!(
        request
            .strategy
            .rules
            .iter()
            .filter(|r| r.priority > 0)
            .count(),
        2
    );
}

#[test]
fn wall_smokes_require_primary_smokes_even_with_locks() {
    use super::tactics::Role;
    let (mut req, mut choices) = fixture();
    let run = |r: &Request, c: &[Choice]| generate(r, c, &[], &solver::Pairs::new(), &[]);
    for wall in [Agent::Viper, Agent::Harbor] {
        choices.get_mut(2).expect("controller").agent = wall;
        choices.last_mut().expect("flex").agent = Agent::Reyna;
        assert!(run(&req, &choices).results.is_empty());
    }
    req.players.get_mut(2).expect("controller").lock = Some(Agent::Harbor);
    choices.last_mut().expect("flex").agent = Agent::Viper;
    assert!(run(&req, &choices).results.is_empty());
    for primary in [
        Agent::Omen,
        Agent::Astra,
        Agent::Clove,
        Agent::Miks,
        Agent::Brimstone,
    ] {
        choices.last_mut().expect("flex").agent = primary;
        assert_eq!(run(&req, &choices).results.len(), 1);
    }
    req.strategy
        .roles
        .iter_mut()
        .find(|l| l.role == Role::Controller)
        .expect("limit")
        .max = 1;
    assert!(run(&req, &choices).results.is_empty());
}

#[test]
fn tactical_jobs_break_ties_without_counting_duplicate_information() {
    let (request, mut choices) = fixture();
    let flex = *choices.last().expect("flex");
    for agent in [Agent::Viper, Agent::Fade] {
        choices.push(Choice { agent, ..flex });
    }
    let result = generate(&request, &choices, &[], &solver::Pairs::new(), &[]);
    let best = result.results.first().expect("result");
    assert!(best.picks.iter().any(|p| p.agent == Agent::Viper));
    assert_eq!(super::tactical::coverage(&best.picks), 3);
}

#[test]
fn round_evidence_is_bounded_by_experience_and_cannot_override_locks() {
    let (mut req, mut choices) = fixture();
    for player in &mut req.players {
        player.lock = choices
            .iter()
            .find(|c| c.user_id == player.user_id)
            .map(|c| c.agent);
    }
    for choice in &mut choices {
        choice.history_delta = 12;
    }
    let run = |request: &Request| {
        generate(request, &choices, &[], &solver::Pairs::new(), &[])
            .results
            .into_iter()
            .next()
            .expect("locked lineup")
    };
    req.strategy.auto_tune = true;
    let adjusted = run(&req);
    assert_eq!(adjusted.experience, 62);
    req.strategy.auto_tune = false;
    let manual = run(&req);
    assert_eq!(manual.experience, 50);
    assert!(manual.picks.iter().all(|c| c.history_delta == 0));
}

#[test]
fn shared_practice_rewards_exact_assignments_even_after_five_games() {
    use super::tactics::{Record, assess};
    let (_, mut picks) = fixture();
    let mut history = solver::Pairs::new();
    let mut two = picks.iter();
    let first = *two.next().expect("first");
    let second = *two.next().expect("second");
    let key = ((second.user_id, second.agent), (first.user_id, first.agent));
    let mut score = |games, ranked, losses| {
        history.insert(
            key,
            Record {
                games,
                ranked,
                losses,
                wins: 0,
            },
        );
        assess(&picks, &history, &[]).familiarity
    };
    assert_eq!(score(5, 0, 5), score(0, 10, 0));
    assert!(score(0, 20, 0) > score(0, 5, 0));
    assert_eq!(score(0, 0, 0), 0);
    assert_eq!(score(0, 10, 0), 5);
    for pick in &mut picks {
        if pick.user_id == first.user_id {
            pick.agent = second.agent;
        } else if pick.user_id == second.user_id {
            pick.agent = first.agent;
        }
    }
    assert_eq!(assess(&picks, &history, &[]).familiarity, 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn ranked_pairs_must_share_a_side(pool: sqlx::PgPool) -> Result<(), crate::error::Error> {
    use crate::history::{Game, Player};
    let id = sqlx::query_scalar!(
        "INSERT INTO users(name,riot_name,password_hash,roles,enabled)
         VALUES('Coach','Coach','test',ARRAY['coach'],true) RETURNING id"
    )
    .fetch_one(&pool)
    .await?;
    let teammate = sqlx::query_scalar!(
        "INSERT INTO users(name,riot_name,password_hash,roles,enabled)
         VALUES('Mate','Mate','test',ARRAY['player'],true) RETURNING id"
    )
    .fetch_one(&pool)
    .await?;
    let other = Uuid::new_v4();
    sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,roles,enabled) VALUES($1,'A','AAA#tag','fixture',ARRAY['player'],true)",other).execute(&pool).await?;
    let mut players = Vec::new();
    for (user, agent, red) in [
        (id, "JETT", true),
        (teammate, "WAYLAY", true),
        (other, "OMEN", false),
    ] {
        let account = Uuid::new_v4();
        sqlx::query!(
            "INSERT INTO premier_links(user_id,puuid) VALUES($1,$2)",
            user,
            account
        )
        .execute(&pool)
        .await?;
        sqlx::query!("INSERT INTO history_sources(user_id) VALUES($1)", user)
            .execute(&pool)
            .await?;
        players.push(Player {
            agent: agent.into(),
            red,
            account,
        });
    }
    let mut tx = pool.begin().await?;
    crate::history::insert(
        &mut tx,
        Uuid::new_v4(),
        None,
        Game {
            map: Map::Bind,
            started: chrono::Utc::now(),
            red_ours: None,
            players,
            rounds: Vec::new(),
        },
    )
    .await
    .expect("fixture");
    tx.commit().await?;
    let pairs = repository::pairs(&pool, Map::Bind).await?;
    assert_eq!(pairs.len(), 1);
    assert!(pairs.values().all(|r| r.ranked == 1 && r.games == 0));
    assert!(repository::pairs(&pool, Map::Haven).await?.is_empty());
    Ok(())
}
