pub mod auth;
pub mod db;
pub mod error;
pub mod openapi;
pub mod ranking;
pub mod user;

pub mod app;

use sqlx::PgPool;
use crate::{
    auth::sessions::SessionRepository, ranking::rankings::RankingRepository, user::UserRepository,
};

#[derive(Clone)]
pub struct AppState {
    users: UserRepository,
    sessions: SessionRepository,
    rankings: RankingRepository,
    pool: PgPool,
}
