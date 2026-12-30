use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use strum::Display;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{extractor::AuthenticatedUser, sessions::InvitationCode},
    error::Error,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Permission {
    Administer,
    ManageMatches,
    Moderate,
    Compose,
    RateAbilities,
    Review,
}

#[derive(
    Clone, Copy, PartialEq, Eq, Hash, Debug, Deserialize, Serialize, ToSchema, sqlx::Type, Display,
)]
#[strum(serialize_all = "lowercase")]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Role {
    Admin,
    Manager,
    Coach,
    Captain,
    Analyst,
    Player,
    Substitute,
}

impl Role {
    pub(crate) fn labels(roles: &[Self]) -> Vec<String> {
        roles.iter().map(ToString::to_string).collect()
    }

    const fn grants(self, permission: Permission) -> bool {
        match self {
            Self::Admin => true,
            Self::Manager => matches!(permission, Permission::ManageMatches | Permission::Moderate),
            Self::Coach => !matches!(permission, Permission::Administer),
            Self::Captain => matches!(
                permission,
                Permission::ManageMatches | Permission::Compose | Permission::Review
            ),
            Self::Analyst => matches!(permission, Permission::Review),
            Self::Player | Self::Substitute => false,
        }
    }
}

#[must_use]
pub fn allows(roles: &[Role], permission: Permission) -> bool {
    roles.iter().any(|role| role.grants(permission))
}

pub(crate) async fn active_roles(pool: &PgPool, id: Uuid) -> Result<Vec<Role>, Error> {
    sqlx::query_scalar!(
        r#"SELECT roles::text[] AS "roles!: Vec<Role>" FROM users WHERE id = $1 AND enabled"#,
        id,
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Error::Unauthorized)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Invite {
    roles: Vec<Role>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Access {
    roles: Vec<Role>,
    enabled: bool,
}

#[derive(Serialize, ToSchema)]
struct Member {
    id: Uuid,
    name: String,
    riot_name: String,
    roles: Vec<Role>,
    enabled: bool,
}

fn validate(roles: &[Role]) -> Result<(), Error> {
    let mut seen = std::collections::HashSet::new();
    (!roles.is_empty() && roles.iter().all(|role| seen.insert(role)))
        .then_some(())
        .ok_or(Error::BadRequest)
}

// All administrative mutations take the same transaction-scoped lock before
// checking the actor and counting admins, including concurrent self-demotions.
async fn admin(pool: &PgPool, id: Uuid) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query!("SELECT 1 AS locked FROM pg_advisory_xact_lock(81823001)")
        .fetch_one(&mut *tx)
        .await?;
    let roles: Vec<Role> = sqlx::query_scalar!(
        r#"SELECT roles::text[] AS "roles!: Vec<Role>" FROM users WHERE id = $1 AND enabled"#,
        id,
    )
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
    let token = InvitationCode::random();
    sqlx::query!(
        "INSERT INTO invitations(token_hash,roles,issued_by) VALUES ($1,$2::text[],$3)",
        &token.hash(),
        &Role::labels(&input.roles),
        actor.id,
    )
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
    let rows = sqlx::query_as!(
        Member,
        r#"SELECT id, name, riot_name, roles::text[] AS "roles!: Vec<Role>", enabled
           FROM users ORDER BY name, id"#,
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(rows))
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
    let changed = sqlx::query!(
        "UPDATE users SET enabled=$2, roles=$3::text[] WHERE id=$1",
        id,
        input.enabled,
        &Role::labels(&input.roles),
    )
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    let remaining: bool = sqlx::query_scalar!(
        r#"SELECT EXISTS(
            SELECT 1 FROM users WHERE enabled AND 'admin' = ANY(roles::text[])
        ) AS "remaining!""#,
    )
    .fetch_one(&mut *tx)
    .await?;
    if !remaining {
        return Err(Error::Conflict);
    }
    if !input.enabled {
        sqlx::query!(
            "UPDATE sessions SET revoked_at=now() WHERE user_id=$1 AND revoked_at IS NULL",
            id,
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query!("DELETE FROM invitations WHERE issued_by=$1", id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
struct Teammate {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
struct TeamContext {
    id: Uuid,
    name: String,
    #[serde(flatten)]
    permissions: Permissions,
    compose: bool,
    coach: bool,
    diagnostics: bool,
    teammates: Vec<Teammate>,
}

#[derive(Serialize, ToSchema)]
struct Permissions {
    admin: bool,
    manage_matches: bool,
    moderate: bool,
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
        permissions: Permissions {
            admin: allows(&roles, Permission::Administer),
            manage_matches: allows(&roles, Permission::ManageMatches),
            moderate: allows(&roles, Permission::Moderate),
        },
        compose: allows(&roles, Permission::Compose),
        coach: allows(&roles, Permission::RateAbilities),
        diagnostics: developer(user.id, &developers),
        teammates: sqlx::query_as!(
            Teammate,
            "SELECT id, name FROM users WHERE enabled ORDER BY name, id",
        )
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
    use super::{Permission, Role, allows, validate};

    #[test]
    fn diagnostics_require_an_explicit_id() {
        let id = uuid::Uuid::new_v4();
        assert!(!super::developer(id, ""));
        assert!(!super::developer(id, "admin,invalid"));
        assert!(super::developer(id, &format!("invalid, {id}")));
    }

    #[test]
    fn roles_use_lowercase_names() {
        let roles =
            serde_json::from_str::<Vec<Role>>(r#"["admin","substitute"]"#).expect("valid roles");
        assert_eq!(roles, [Role::Admin, Role::Substitute]);
        assert!(serde_json::from_str::<Role>(r#""owner""#).is_err());
        assert_eq!(serde_json::json!(Role::Captain), "captain");
    }

    #[test]
    fn roles_are_additive() {
        let roles = [Role::Player, Role::Analyst, Role::Captain];
        assert!(allows(&roles, Permission::Review));
        assert!(allows(&roles, Permission::Compose));
        assert!(!allows(&roles, Permission::Administer));
        assert!(!allows(&roles, Permission::Moderate));
        assert!(validate(&[]).is_err());
        assert!(validate(&[Role::Admin, Role::Admin]).is_err());
    }
}

#[cfg(test)]
mod database_tests {
    use super::{Access, Role, set_access};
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
        sqlx::query!(
            "INSERT INTO users(id,name,riot_name,password_hash,roles,enabled)
            VALUES($1,'Admin','Test','fixture',ARRAY['admin'],true)",
            id,
        )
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
                roles: vec![Role::Player],
            };
            assert!(matches!(
                set_access(actor, State(state.clone()), Path(id), Json(input)).await,
                Err(Error::Conflict)
            ));
        }
        assert_eq!(super::active_roles(&pool, id).await?, vec![Role::Admin]);
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn invitation_consumption_rolls_back_on_duplicate(pool: PgPool) -> Result<(), Error> {
        let digest = vec![1_u8; 32];
        sqlx::query!(
            "INSERT INTO invitations(token_hash,roles) VALUES($1,ARRAY['player'])",
            &digest,
        )
        .execute(&pool)
        .await?;
        sqlx::query!(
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
