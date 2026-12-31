pub mod auth;
pub mod db;
pub mod error;
pub mod openapi;
pub mod premier;
pub mod ranking;
pub mod user;

pub mod access;
pub mod app;
mod attendance;
mod comments;
mod compositions;
mod crud;
mod history;

use crate::{auth::service::AuthService, ranking::rankings::RankingRepository};
use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    auth: AuthService,
    rankings: RankingRepository,
    pool: PgPool,
}

mod matches;
pub mod valorant;
