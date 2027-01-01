use super::Game;
use crate::premier::SyncError;
use uuid::Uuid;

pub async fn insert(
    connection: &mut sqlx::PgConnection,
    id: Uuid,
    match_id: Option<Uuid>,
    game: Game,
) -> Result<(), SyncError> {
    sqlx::query!("INSERT INTO observed_games(riot_id,match_id,map,played_at,red_ours) VALUES($1,$2,$3,$4,$5)",id,match_id,game.map,game.started,game.red_ours).execute(&mut *connection).await?;
    for p in game.players {
        sqlx::query!(
            "INSERT INTO observed_picks(game_id,red,agent,user_id) VALUES($1,$2,$3,
            (SELECT l.user_id FROM premier_links l JOIN history_sources s USING(user_id)
            JOIN users u ON u.id=l.user_id AND u.enabled WHERE l.puuid=$4 AND $5))",
            id,
            p.red,
            p.agent,
            p.account,
            match_id.is_none()
        )
        .execute(&mut *connection)
        .await?;
    }
    for (number, r) in (1_i16..).zip(game.rounds) {
        let events = serde_json::to_string(&r.events)?;
        sqlx::query!("INSERT INTO game_rounds(game_id,number,red_won,outcome,site,events) VALUES($1,$2,$3,$4,$5,$6::text::jsonb)",id,number,r.red_won,r.outcome,r.site,events).execute(&mut *connection).await?;
    }
    Ok(())
}
