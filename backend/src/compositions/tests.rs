use super::{model::{Choice,Player,Rating,Request,Skill,Strategy},repository,solver};
use crate::valorant::{Agent,Map,Rank};
use uuid::Uuid;

fn fixture()->(Request,Vec<Choice>){
 let choices=[Agent::Jett,Agent::Sova,Agent::Skye,Agent::Killjoy,Agent::Reyna].map(|agent|Choice{user_id:Uuid::new_v4(),agent,rank:Some(Rank::Main),games:0,experience:50});
 let players=choices.iter().map(|p|Player{user_id:p.user_id,lock:None}).collect();
 (Request{map:Map::Bind,players,strategy:Strategy::defaults(Map::Bind),bans:vec![],allow_average:false,allow_unrated:false,allow_bad:false,event_id:None},choices.to_vec())
}

#[test]
fn comfort_and_utility(){
 let (mut request,mut choices)=fixture();
 let last=*choices.last().expect("fifth");
 choices.push(Choice{agent:Agent::Astra,rank:Some(Rank::Good),..last});
 let ratings=[Rating{agent:Agent::Astra,skill:Skill::Smoke,value:100,baseline:100,samples:0}];
 let run=|r:&Request|solver::generate(r,&choices,&ratings,&solver::Pairs::new());
 let results=run(&request).results;
 assert_eq!(results.len(),2);
 assert!(results.first().expect("best").picks.iter().any(|p|p.agent==Agent::Astra));
 request.strategy.rules.iter_mut().find(|r|r.skill==Skill::Smoke).expect("smoke").specialist=90;
 request.bans.push(Agent::Astra);
 assert!(run(&request).results.is_empty());
 request.players.pop();
 assert!(!request.valid());
}

#[sqlx::test(migrations="./migrations")]
async fn global_fallback(pool:sqlx::PgPool)->Result<(),crate::error::Error>{
 let (request,choices)=fixture();
 for c in &choices{
 sqlx::query!("INSERT INTO users(id,name,riot_name,password_hash,enabled) VALUES($1,$2::text,$2::text,'test',true)",c.user_id,c.user_id.to_string()).execute(&pool).await?;
 sqlx::query!("INSERT INTO global_rankings(user_id,agent,rank) VALUES($1,$2,'MAIN')",c.user_id,c.agent).execute(&pool).await?;
 }
 let ratings=repository::ratings(&pool,request.map).await?;
 let pairs=repository::pairs(&pool,request.map).await?;
 let pool_choices=repository::choices(&pool,&request).await?;
 assert_eq!(solver::generate(&request,&pool_choices,&ratings,&pairs).results.len(),1);
 sqlx::query!("INSERT INTO rankings(user_id,map,agent,rank) SELECT user_id,'BIND',agent,'NOTPLAYED' FROM global_rankings").execute(&pool).await?;
 let pool_choices=repository::choices(&pool,&request).await?;
 assert!(solver::generate(&request,&pool_choices,&ratings,&pairs).results.is_empty());
 Ok(())
}
