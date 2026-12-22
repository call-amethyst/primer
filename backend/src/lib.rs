pub mod auth;
pub mod db;
pub mod error;
pub mod openapi;
pub mod ranking;
pub mod user;

pub mod app;
#[cfg(feature = "notes-preview")]
mod crud;
#[cfg(feature = "notes-preview")]
mod notes;

use crate::{auth::service::AuthService, ranking::rankings::RankingRepository};
#[cfg(feature = "notes-preview")]
use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    auth: AuthService,
    rankings: RankingRepository,
    #[cfg(feature = "notes-preview")]
    pool: PgPool,
}
