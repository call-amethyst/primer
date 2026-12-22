use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::types::PgInterval, query_as};
use uuid::Uuid;

use crate::{auth::extractor::Identity, error::Error, user::User};

#[non_exhaustive]
pub struct TokenPair {
    pub access: Token,
    pub refresh: Token,
}

impl TokenPair {
    #[must_use]
    pub fn random() -> Self {
        Self {
            access: Token::random(),
            refresh: Token::random(),
        }
    }
}

pub struct Token(pub [u8; 32]);

impl Token {
    #[must_use]
    pub fn random() -> Self {
        Self(rand::random())
    }

    #[must_use]
    pub fn from_base_64(value: &str) -> Option<Self> {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(value)
            .ok()
            .and_then(|value| value.try_into().ok())
            .map(Token)
    }

    #[must_use]
    pub fn hash(&self) -> [u8; 32] {
        Sha256::digest(self.0).into()
    }

    #[must_use]
    pub fn base_64(&self) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.0)
    }
}

#[non_exhaustive]
pub struct Session {
    pub id: Uuid,

    pub created_at: DateTime<Utc>,
    pub refreshed_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub access_expires_at: DateTime<Utc>,

    pub access_token_hash: Vec<u8>,
    pub refresh_token_hash: Vec<u8>,
}

#[derive(Clone)]
pub(crate) struct SessionRepository {
    pool: PgPool,
}

impl SessionRepository {
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn create(
        &self,
        user: &User,
        session_validity: Duration,
        refresh_validity: Duration,
        tokens: &TokenPair,
    ) -> Result<Session, Error> {
        let session = query_as!(
            Session,
            "INSERT INTO sessions 
                        (user_id, expires_at, access_expires_at, 
                        access_token_hash, refresh_token_hash) 
            VALUES ($1, now() + $2, now() + $3, $4, $5)
            RETURNING id, created_at, refreshed_at, 
                        expires_at, access_expires_at, 
                        access_token_hash, refresh_token_hash",
            user.id,
            PgInterval::try_from(session_validity).ok(),
            PgInterval::try_from(refresh_validity).ok(),
            &tokens.access.hash(),
            &tokens.refresh.hash(),
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(session)
    }

    pub async fn user(&self, token: &Token) -> Result<Identity, Error> {
        // Use a bound runtime query until the changed SQL can be prepared
        // against PostgreSQL. Do not invent offline SQLx metadata.
        let (id, name, riot_name) = sqlx::query_as::<_, (Uuid, String, String)>(
            "SELECT users.id, users.name, users.riot_name
             FROM users
             JOIN sessions ON sessions.user_id = users.id
             WHERE sessions.access_token_hash = $1
               AND sessions.expires_at > now()
               AND sessions.access_expires_at > now()
               AND sessions.revoked_at IS NULL",
        )
        .bind(token.hash().to_vec())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Error::Unauthorized)?;

        Ok(Identity {
            id,
            name,
            riot_name,
        })
    }

    pub async fn rotate(
        &self,
        user_id: &Uuid,
        refresh: &Token,
        tokens: &TokenPair,
        access_validity: Duration,
    ) -> Result<Session, Error> {
        query_as!(
            Session,
            "UPDATE sessions
        SET
            access_token_hash = $3,
            refresh_token_hash = $4,
            refreshed_at = now(),
            access_expires_at = now() + $5
        WHERE
            user_id = $2
            AND refresh_token_hash = $1
            AND expires_at > now()
            AND revoked_at IS NULL
        RETURNING
            id,
            created_at,
            refreshed_at,
            expires_at,
            access_expires_at,
            access_token_hash,
            refresh_token_hash",
            &refresh.hash(),
            user_id,
            &tokens.access.hash(),
            &tokens.refresh.hash(),
            PgInterval::try_from(access_validity).map_err(|_| Error::Internal)?,
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Error::Unauthorized)
    }

    pub async fn sessions(&self, user: &User) -> Result<Vec<Session>, Error> {
        let sessions = query_as!(
            Session,
            "SELECT id, created_at, refreshed_at, 
                    expires_at, access_expires_at, 
                    access_token_hash, refresh_token_hash
            FROM sessions
            WHERE user_id=$1
            ",
            user.id
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::{SessionRepository, TokenPair};
    use crate::error::Error;
    use sqlx::PgPool;
    use uuid::Uuid;

    #[sqlx::test(migrations = "./migrations")]
    async fn access_expiry_is_independent_of_session_expiry(pool: PgPool) -> Result<(), Error> {
        let user_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, name, riot_name, password_hash) VALUES ($1, $2, $3, $4)",
        )
        .bind(user_id)
        .bind("Test")
        .bind(user_id.to_string())
        .bind("unused test fixture")
        .execute(&pool)
        .await?;

        let tokens = TokenPair::random();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (user_id, expires_at, access_expires_at, access_token_hash, refresh_token_hash)
             VALUES ($1, now() + interval '1 day', now() + interval '1 hour', $2, $3) RETURNING id",
        )
        .bind(user_id)
        .bind(tokens.access.hash().to_vec())
        .bind(tokens.refresh.hash().to_vec())
        .fetch_one(&pool)
        .await?;

        let repo = SessionRepository::new(pool.clone());
        assert_eq!(repo.user(&tokens.access).await?.id, user_id);
        sqlx::query(
            "UPDATE sessions SET access_expires_at = now() - interval '1 second' WHERE id = $1",
        )
        .bind(id)
        .execute(&pool)
        .await?;
        assert!(matches!(
            repo.user(&tokens.access).await,
            Err(Error::Unauthorized)
        ));
        Ok(())
    }
}
