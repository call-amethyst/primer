use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};

use uuid::Uuid;

use crate::{AppState, auth::sessions::Token, error::Error};

/// Only non-secret identity fields are available to protected endpoints.
pub struct Identity {
    pub id: Uuid,
    pub name: String,
    pub riot_name: String,
}

pub struct AuthenticatedUser(pub Identity);

impl FromRequestParts<AppState> for AuthenticatedUser {
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if let Some(auth) = parts.headers.get(AUTHORIZATION) {
            let token = extract_bearer_token(auth.to_str().map_err(|_| Error::Unauthorized)?)
                .ok_or(Error::Unauthorized)?;
            let token = Token::from_base_64(token).ok_or(Error::Unauthorized)?;
            let user = state.auth.authenticate(&token).await?;
            crate::access::active_roles(&state.pool, user.id).await?;
            Ok(AuthenticatedUser(user))
        } else {
            Err(Error::Unauthorized)
        }
    }
}

fn extract_bearer_token(header: &str) -> Option<&str> {
    let (scheme, token) = header.split_once(' ')?;

    if scheme.eq_ignore_ascii_case("bearer") && !token.is_empty() {
        Some(token)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::extract_bearer_token;

    #[test]
    fn bearer_scheme_is_case_insensitive() {
        assert_eq!(extract_bearer_token("bEaReR abc"), Some("abc"));
    }

    #[test]
    fn rejects_missing_or_wrong_scheme() {
        assert_eq!(extract_bearer_token("Basic abc"), None);
        assert_eq!(extract_bearer_token("Bearer"), None);
        assert_eq!(extract_bearer_token("Bearer "), None);
    }
}
