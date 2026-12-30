use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use chrono::Duration;
use uuid::Uuid;

use crate::{
    auth::{
        extractor::Identity,
        sessions::{
            AccessToken, InvitationCode, RefreshToken, Session, SessionRepository, TokenPair,
        },
    },
    error::Error,
    user::UserRepository,
};

#[derive(Clone)]
pub struct AuthService {
    users: UserRepository,
    sessions: SessionRepository,
}

pub struct IssuedSession {
    pub user_id: Uuid,
    pub session: Session,
    pub tokens: TokenPair,
}

impl AuthService {
    pub(crate) const fn new(users: UserRepository, sessions: SessionRepository) -> Self {
        Self { users, sessions }
    }

    pub(crate) async fn register(
        &self,
        name: &str,
        riot_name: &str,
        password: String,
        invitation: &str,
    ) -> Result<(), Error> {
        if name.trim().is_empty()
            || riot_name.trim().is_empty()
            || password.is_empty()
            || invitation.len() != 43
            || name.chars().count() > 255
            || riot_name.chars().count() > 255
        {
            return Err(Error::BadRequest);
        }
        let digest = InvitationCode::from_base_64(invitation)
            .ok_or(Error::Forbidden)?
            .hash();
        self.users.check_invitation(&digest).await?;
        let hash = tokio::task::spawn_blocking(move || {
            Argon2::default()
                .hash_password(password.as_bytes())
                .map(|hash| hash.to_string())
                .map_err(|_| Error::Internal)
        })
        .await
        .map_err(|_| Error::Internal)??;
        self.users.insert(name, riot_name, &hash, &digest).await
    }

    pub(crate) async fn login(
        &self,
        riot_name: &str,
        password: String,
    ) -> Result<IssuedSession, Error> {
        let user = self
            .users
            .with_riot_name(riot_name)
            .await
            .map_err(|error| {
                if matches!(error, Error::NotFound) {
                    Error::Unauthorized
                } else {
                    error
                }
            })?;
        let hash = user.password_hash.clone();
        tokio::task::spawn_blocking(move || {
            let hash = PasswordHash::new(&hash).map_err(|_| Error::Internal)?;
            Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .map_err(|_| Error::Unauthorized)
        })
        .await
        .map_err(|_| Error::Internal)??;

        let tokens = TokenPair::random();
        let session = self
            .sessions
            .create(&user, Duration::days(30), Duration::hours(1), &tokens)
            .await?;
        Ok(IssuedSession {
            user_id: user.id,
            session,
            tokens,
        })
    }

    pub(crate) async fn refresh(
        &self,
        user_id: Uuid,
        refresh: &str,
    ) -> Result<IssuedSession, Error> {
        let refresh = RefreshToken::from_base_64(refresh).ok_or(Error::Unauthorized)?;
        let tokens = TokenPair::random();
        let session = self
            .sessions
            .rotate(&user_id, &refresh, &tokens, Duration::hours(1))
            .await?;
        Ok(IssuedSession {
            user_id,
            session,
            tokens,
        })
    }

    pub(crate) async fn authenticate(&self, token: &AccessToken) -> Result<Identity, Error> {
        self.sessions.user(token).await
    }
}
