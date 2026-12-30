use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::types::PgInterval, query_as};
use uuid::Uuid;

use crate::{auth::extractor::Identity, error::Error, user::User};

#[non_exhaustive]
pub struct TokenPair {
    pub access: AccessToken,
    pub refresh: RefreshToken,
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

// The wire representation is identical, but tokens are not interchangeable.
pub struct Access;
pub struct Refresh;
pub struct Invitation;

pub type AccessToken = Token<Access>;
pub type RefreshToken = Token<Refresh>;
pub type InvitationCode = Token<Invitation>;

pub struct Token<Purpose> {
    bytes: [u8; 32],
    purpose: std::marker::PhantomData<Purpose>,
}

impl<Purpose> Token<Purpose> {
    const fn new(bytes: [u8; 32]) -> Self {
        Self {
            bytes,
            purpose: std::marker::PhantomData,
        }
    }

    #[must_use]
    pub fn random() -> Self {
        Self::new(rand::random())
    }

    #[must_use]
    pub fn from_base_64(value: &str) -> Option<Self> {
        if value.len() != 43 {
            return None;
        }
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(value)
            .ok()?;
        Some(Self::new(bytes.try_into().ok()?))
    }

    #[must_use]
    pub fn hash(&self) -> [u8; 32] {
        Sha256::digest(self.bytes).into()
    }

    #[must_use]
    pub fn base_64(&self) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.bytes)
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
        let mut tx = self.pool.begin().await?;
        sqlx::query!(
            "SELECT id FROM users WHERE id=$1 AND enabled FOR SHARE",
            user.id,
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Unauthorized)?;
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
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(session)
    }

    pub async fn user(&self, token: &AccessToken) -> Result<Identity, Error> {
        query_as!(
            Identity,
            "SELECT users.id, users.name, users.riot_name
             FROM users
             JOIN sessions ON sessions.user_id = users.id
             WHERE sessions.access_token_hash = $1
               AND sessions.expires_at > now()
               AND sessions.access_expires_at > now()
               AND sessions.revoked_at IS NULL",
            &token.hash(),
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(Error::Unauthorized)
    }

    pub async fn rotate(
        &self,
        user_id: &Uuid,
        refresh: &RefreshToken,
        tokens: &TokenPair,
        access_validity: Duration,
    ) -> Result<Session, Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query!(
            "SELECT id FROM users WHERE id=$1 AND enabled FOR SHARE",
            user_id,
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Unauthorized)?;
        let session = query_as!(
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
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Unauthorized)?;
        tx.commit().await?;
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::{AccessToken, SessionRepository, TokenPair};
    use crate::error::Error;
    use sqlx::PgPool;
    use uuid::Uuid;

    #[test]
    fn token_round_trip_requires_canonical_encoding() {
        let token = AccessToken::random();
        let encoded = token.base_64();
        let decoded = AccessToken::from_base_64(&encoded).expect("canonical token");
        assert_eq!(decoded.hash(), token.hash());
        for malformed in ["", &"A".repeat(42), &"!".repeat(43), &format!("{encoded}=")] {
            assert!(AccessToken::from_base_64(malformed).is_none());
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn access_expiry_is_independent_of_session_expiry(pool: PgPool) -> Result<(), Error> {
        let user_id = Uuid::new_v4();
        sqlx::query!(
            "INSERT INTO users (id, name, riot_name, password_hash) VALUES ($1, $2, $3, $4)",
            user_id,
            "Test",
            user_id.to_string(),
            "unused test fixture",
        )
        .execute(&pool)
        .await?;

        let tokens = TokenPair::random();
        let id: Uuid = sqlx::query_scalar!(
            "INSERT INTO sessions
                 (user_id, expires_at, access_expires_at, access_token_hash, refresh_token_hash)
             VALUES ($1, now() + interval '1 day', now() + interval '1 hour', $2, $3)
             RETURNING id",
            user_id,
            &tokens.access.hash(),
            &tokens.refresh.hash(),
        )
        .fetch_one(&pool)
        .await?;

        let repo = SessionRepository::new(pool.clone());
        assert_eq!(repo.user(&tokens.access).await?.id, user_id);
        sqlx::query!(
            "UPDATE sessions SET access_expires_at = now() - interval '1 second' WHERE id = $1",
            id,
        )
        .execute(&pool)
        .await?;
        assert!(matches!(
            repo.user(&tokens.access).await,
            Err(Error::Unauthorized)
        ));
        Ok(())
    }
}
