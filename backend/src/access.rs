use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{extractor::AuthenticatedUser, sessions::Token},
    error::Error,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Permission {
    Administer,
    ManageMatches,
    Moderate,
    Compose,
    Review,
}

#[must_use]
pub fn allows(roles: &[String], permission: Permission) -> bool {
    roles.iter().any(|role| match role.as_str() {
        "admin" => true,
        "manager" => matches!(permission, Permission::ManageMatches | Permission::Moderate),
        "coach" => permission != Permission::Administer,
        "captain" => matches!(
            permission,
            Permission::ManageMatches | Permission::Compose | Permission::Review
        ),
        "analyst" => permission == Permission::Review,
        _ => false,
    })
}

pub(crate) async fn active_roles(pool: &PgPool, id: Uuid) -> Result<Vec<String>, Error> {
    sqlx::query_scalar("SELECT roles::text[] FROM users WHERE id = $1 AND enabled")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(Error::Unauthorized)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Invite {
    roles: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Access {
    roles: Vec<String>,
    enabled: bool,
}

#[derive(Serialize, ToSchema)]
struct Member {
    id: Uuid,
    name: String,
    riot_name: String,
    roles: Vec<String>,
    enabled: bool,
}

fn validate(roles: &[String]) -> Result<(), Error> {
    let mut seen = std::collections::HashSet::new();
    if roles.is_empty()
        || roles.iter().any(|s| {
            !matches!(
                s.as_str(),
                "admin" | "manager" | "coach" | "captain" | "player" | "substitute" | "analyst"
            ) || !seen.insert(s)
        })
    {
        return Err(Error::BadRequest);
    }
    Ok(())
}

// All administrative mutations take the same transaction-scoped lock before
// checking the actor and counting admins, including concurrent self-demotions.
async fn admin(pool: &PgPool, id: Uuid) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(81823001)")
        .execute(&mut *tx)
        .await?;
    let roles: Vec<String> =
        sqlx::query_scalar("SELECT roles::text[] FROM users WHERE enabled AND id=$1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::Forbidden)?;
    if !allows(&roles, Permission::Administer) {
        return Err(Error::Forbidden);
    }
    Ok(tx)
}

#[utoipa::path(post, path="/invitations", request_body=Invite,
    responses((status=201, description="Single-use invitation", body=String), (status=403, description="Admin required")))]
async fn invite(
    AuthenticatedUser(actor): AuthenticatedUser,
    State(state): State<AppState>,
    Json(input): Json<Invite>,
) -> Result<(StatusCode, Json<String>), Error> {
    validate(&input.roles)?;
    let mut tx = admin(&state.pool, actor.id).await?;
    let token = Token::random();
    sqlx::query("INSERT INTO invitations(token_hash,roles,issued_by) VALUES ($1,$2::text[],$3)")
        .bind(token.hash().to_vec())
        .bind(input.roles)
        .bind(actor.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(token.base_64())))
}

#[utoipa::path(get, path="/users", responses((status=200, description="Team accounts", body=Vec<Member>)))]
async fn members(
    AuthenticatedUser(actor): AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<Member>>, Error> {
    let mut tx = admin(&state.pool, actor.id).await?;
    let rows = sqlx::query_as::<_, (Uuid, String, String, Vec<String>, bool)>(
        "SELECT id,name,riot_name,roles::text[],enabled FROM users ORDER BY name,id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, name, riot_name, roles, enabled)| Member {
                id,
                name,
                riot_name,
                roles,
                enabled,
            })
            .collect(),
    ))
}

#[utoipa::path(put, path="/users/{id}/access", request_body=Access,
    params(("id"=Uuid, Path, description="Member")),
    responses((status=204, description="Updated"), (status=409, description="Last active admin")))]
async fn set_access(
    AuthenticatedUser(actor): AuthenticatedUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<Access>,
) -> Result<StatusCode, Error> {
    validate(&input.roles)?;
    let mut tx = admin(&state.pool, actor.id).await?;
    let changed = sqlx::query("UPDATE users SET enabled=$2, roles=$3::text[] WHERE id=$1")
        .bind(id)
        .bind(input.enabled)
        .bind(input.roles)
        .execute(&mut *tx)
        .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    let remaining: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM users WHERE enabled AND 'admin'=ANY(roles::text[]))",
    )
    .fetch_one(&mut *tx)
    .await?;
    if !remaining {
        return Err(Error::Conflict);
    }
    if !input.enabled {
        sqlx::query("UPDATE sessions SET revoked_at=now() WHERE user_id=$1 AND revoked_at IS NULL")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM invitations WHERE issued_by=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
struct Teammate {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
struct TeamContext {
    id: Uuid,
    name: String,
    admin: bool,
    manage_matches: bool,
    moderate: bool,
    diagnostics: bool,
    teammates: Vec<Teammate>,
}

fn developer(id: Uuid, configured: &str) -> bool {
    configured
        .split(',')
        .any(|value| Uuid::parse_str(value.trim()).ok() == Some(id))
}

#[utoipa::path(get, path="/team", responses((status=200, description="Current permissions and active display names", body=TeamContext)))]
async fn team_context(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<TeamContext>, Error> {
    let roles = active_roles(&state.pool, user.id).await?;
    let developers = std::env::var("PRIMER_DEV_USER_IDS").unwrap_or_default();
    Ok(Json(TeamContext {
        id: user.id,
        name: user.name,
        admin: allows(&roles, Permission::Administer),
        manage_matches: allows(&roles, Permission::ManageMatches),
        moderate: allows(&roles, Permission::Moderate),
        diagnostics: developer(user.id, &developers),
        teammates: sqlx::query_as("SELECT id, name FROM users WHERE enabled ORDER BY name, id")
            .fetch_all(&state.pool)
            .await?,
    }))
}

pub(crate) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(team_context))
        .routes(routes!(members))
        .routes(routes!(invite))
        .routes(routes!(set_access))
}

#[cfg(test)]
mod tests {
    use super::{Permission, allows, validate};

    #[test]
    fn diagnostics_require_an_explicit_id() {
        let id = uuid::Uuid::new_v4();
        assert!(!super::developer(id, ""));
        assert!(!super::developer(id, "admin,invalid"));
        assert!(super::developer(id, &format!("invalid, {id}")));
    }

    #[test]
    fn roles_are_additive() {
        let roles = vec![
            "player".to_owned(),
            "analyst".to_owned(),
            "captain".to_owned(),
        ];
        assert!(allows(&roles, Permission::Review));
        assert!(allows(&roles, Permission::Compose));
        assert!(!allows(&roles, Permission::Administer));
        assert!(!allows(&roles, Permission::Moderate));
        assert!(validate(&[]).is_err());
        assert!(validate(&["admin".to_owned(), "admin".to_owned()]).is_err());
    }
}

#[cfg(test)]
mod database_tests {
    use super::{Access, set_access};
    use crate::{
        AppState,
        auth::{
            extractor::{AuthenticatedUser, Identity},
            service::AuthService,
            sessions::SessionRepository,
        },
        error::Error,
        ranking::rankings::RankingRepository,
        user::UserRepository,
    };
    use axum::{
        Json,
        extract::{Path, State},
    };
    use sqlx::PgPool;
    use uuid::Uuid;

    #[sqlx::test(migrations = "./migrations")]
    async fn last_admin_is_preserved(pool: PgPool) -> Result<(), Error> {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users(id,name,riot_name,password_hash,roles,enabled)
            VALUES($1,'Admin','Test','fixture',ARRAY['admin'],true)",
        )
        .bind(id)
        .execute(&pool)
        .await?;
        let state = AppState {
            auth: AuthService::new(
                UserRepository::new(pool.clone()),
                SessionRepository::new(pool.clone()),
            ),
            rankings: RankingRepository::new(pool.clone()),
            pool: pool.clone(),
        };
        for enabled in [true, false] {
            let actor = AuthenticatedUser(Identity {
                id,
                name: "Admin".into(),
                riot_name: "Test".into(),
            });
            let input = Access {
                enabled,
                roles: vec!["player".into()],
            };
            assert!(matches!(
                set_access(actor, State(state.clone()), Path(id), Json(input)).await,
                Err(Error::Conflict)
            ));
        }
        assert_eq!(
            super::active_roles(&pool, id).await?,
            vec!["admin".to_owned()]
        );
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn invitation_consumption_rolls_back_on_duplicate(pool: PgPool) -> Result<(), Error> {
        let digest = vec![1_u8; 32];
        sqlx::query("INSERT INTO invitations(token_hash,roles) VALUES($1,ARRAY['player'])")
            .bind(&digest)
            .execute(&pool)
            .await?;
        sqlx::query(
            "INSERT INTO users(name,riot_name,password_hash) VALUES('taken','taken','fixture')",
        )
        .execute(&pool)
        .await?;
        let users = UserRepository::new(pool);
        assert!(matches!(
            users.insert("test", "taken", "fixture", &digest).await,
            Err(Error::Duplicate)
        ));
        users.insert("test", "free", "fixture", &digest).await?;
        assert!(matches!(
            users.insert("test", "another", "fixture", &digest).await,
            Err(Error::Forbidden)
        ));
        Ok(())
    }
}
