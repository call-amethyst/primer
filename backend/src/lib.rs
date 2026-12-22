pub mod auth;
pub mod db;
pub mod error;
pub mod openapi;
pub mod ranking;
pub mod user;

pub mod app;

use sqlx::PgPool;
use crate::{
    auth::service::AuthService, ranking::rankings::RankingRepository,
};

#[derive(Clone)]
pub struct AppState {
    auth: AuthService,
    rankings: RankingRepository,
    pool: PgPool,
}
