# Backend development

## Run the API

Start PostgreSQL from the repository root. The following commands use the
local Compose credentials.

```sh
docker compose up -d db
cd backend
export DATABASE_URL=postgres://app:devpassword@localhost:5432/app
cargo sqlx migrate run
cargo run --locked
```

Notes are available at `/api/v1/users/me/notes`. The client supplies a game
label and note content. Authentication determines the owner. List requests
accept `limit` (1–100, default 50) and `offset` (default 0).

## Add a user-owned resource

1. Add a migration containing UUID `id` and `user_id` columns.
2. Define a model with `#[derive(OwnedCrud)]` and
   `#[crud(table = "notes", insert = "game, content", patch = "content")]`.
3. Define sibling `Create<Model>` and `Update<Model>` structs. List only
   fields you want users to write. IDs and ownership cannot be writable.
4. Invoke `owned_crud_routes!` with the collection and item paths and the
   async validation functions. Register generated handlers individually
   with `routes!`. Omit one and register a custom operation instead if needed.
5. Register the router, generate SQLx metadata, and run tests.

See [notes.rs](src/notes.rs) for the full example. The derive generates
static SQLx queries using the model fields as the projection. Add specialized
queries in a separate repository impl. Use database constraints or a
transaction for rules that must hold atomically with a write.

## Verify changes

Run these commands from `backend/` with the migrated development database.
SQLx tests require permission to create test databases.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
cargo sqlx prepare --check -- --all-targets
SQLX_OFFLINE=true cargo check --workspace --all-targets --locked
```

After changing checked queries, run `cargo sqlx prepare -- --all-targets`
and commit the updated `.sqlx/` files alongside the code.

## Remaining milestones

- Add typed configuration, structured errors and reusable validation extractors.
- Add cookie sessions with CSRF protection, logout/revocation, and rate limits;
  keep existing bearer contracts until the Angular migration is coordinated.
- Support ranking-specific composite keys and upsert in the macro before
  migrating ranking routes. The existing bulk transaction logic is now
  repository-owned.
- Add full HTTP integration tests for generated routes, validation and auth.
- Add resource scaffolding only once the reference resource is stable.
