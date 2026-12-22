use sqlx::{PgPool, query, query_as};
use uuid::Uuid;

use crate::error::Error;

pub struct User {
    pub id: Uuid,
    pub name: String,
    pub riot_name: String,
    pub password_hash: String,
}

#[derive(Clone)]
pub(crate) struct UserRepository {
    pool: PgPool,
}

impl UserRepository {
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn check_invitation(&self, digest: &[u8]) -> Result<(), Error> {
        sqlx::query("SELECT 1 FROM invitations WHERE token_hash=$1 AND expires_at>now()")
            .bind(digest)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(Error::Forbidden)?;
        Ok(())
    }

    pub async fn insert(
        &self,
        name: &str,
        riot_name: &str,
        password_hash: &str,
        digest: &[u8],
    ) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        let roles: Vec<String> = sqlx::query_scalar(
            "DELETE FROM invitations WHERE token_hash=$1 AND expires_at>now() RETURNING roles::text[]")
            .bind(digest).fetch_optional(&mut *tx).await?.ok_or(Error::Forbidden)?;
        query!(
            "INSERT INTO users (name, riot_name, password_hash) VALUES ($1, $2, $3)",
            name,
            riot_name,
            password_hash
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE users SET enabled=true, roles=$2::text[] WHERE riot_name=$1")
            .bind(riot_name)
            .bind(roles)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn with_id(&self, id: &Uuid) -> Result<User, Error> {
        let user = query_as!(
            User,
            "SELECT id, name, riot_name, password_hash FROM users WHERE id=$1",
            id
        )
        .fetch_optional(&self.pool)
        .await?;
        user.ok_or(Error::NotFound)
    }
    pub async fn with_riot_name(&self, riot_name: &str) -> Result<User, Error> {
        let user = query_as!(
            User,
            "SELECT id, name, riot_name, password_hash FROM users WHERE riot_name=$1",
            riot_name
        )
        .fetch_optional(&self.pool)
        .await?;
        user.ok_or(Error::NotFound)
    }
}
