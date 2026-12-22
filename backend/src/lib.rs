pub mod auth;
pub mod db;
pub mod error;
pub mod openapi;
pub mod ranking;
pub mod user;

pub mod app;
pub mod access;
mod crud;
mod comments;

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
