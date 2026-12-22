# Backend refactor — draft

This branch is an incremental prototype, not a verified replacement for main.
The source snapshot was retrieved through GitHub. Rust, PostgreSQL and Docker
were not available in the editing environment, so formatting, compilation,
Clippy, SQLx preparation and tests must still be run.

## Implemented

- Owned, clonable PostgreSQL pool handles and a reusable application builder.
- Authentication service, explicit access expiration, credential-free request
  identity, and blocking password hashing moved off async workers.
- An opt-in `OwnedCrud` derive that generates literal SQLx statements for
  UUID-keyed, user-owned tables with explicit writable DTO fields.
- A router macro that generates five documented handlers, each invoking
  ordinary asynchronous validation hooks where applicable.
- A notes reference resource and database tests for ownership isolation
  and access expiration.

## Verify locally

From the repository root, start the development database:

```sh
docker compose up -d db
cd backend
export DATABASE_URL=postgres://app:devpassword@localhost:5432/app
cargo sqlx migrate run
cargo fmt --all
cargo test -p primer-macros
SQLX_OFFLINE=false cargo sqlx prepare -- --all-targets --features notes-preview
cargo check --locked --features notes-preview
cargo clippy --workspace --all-targets --features notes-preview
cargo test --workspace --features notes-preview
SQLX_OFFLINE=true cargo check --locked
SQLX_OFFLINE=true cargo check --locked --features notes-preview
```

These commands are proposed and have not been executed. Use an isolated local
database; SQLx database tests require permission to create test databases.
Review the generated SQLx cache and commit it after successful preparation.

The session lookup uses `query_as!` to map the three public user fields to `Identity`.
Verify the projected offline cache against a migrated PostgreSQL database with
`cargo sqlx prepare --check -- --all-targets --features notes-preview`.

## New conventional resource

1. Add a migration containing UUID `id` and `user_id` columns.
2. Define a model with `#[derive(OwnedCrud)]` and
   `#[crud(table = "notes", insert = "game, content", patch = "content")]`.
3. Define sibling `Create<Model>` and `Update<Model>` structs. List only
   fields you want users to write. IDs and ownership cannot be writable.
4. Invoke `owned_crud_routes!` with the collection and item paths and the
   async validation functions. Register generated handlers individually
   with `routes!`; omit one and register a custom operation instead if needed.
5. Register the router, generate SQLx metadata, and run tests.

The notes example is enabled with `cargo run --features notes-preview`.
Its endpoints are under `/api/v1/users/me/notes`; the game field is a
free-text game label, not a foreign key. Pagination uses bounded limit and
offset. The migration is additive and runs even when the flag is disabled.

The derived repository is intentionally not an ORM: projected columns come
from the row struct, SQL is statically generated, operations are ordinary
methods, and specialized queries can live in an additional repository impl.
The prototype assumes a UUID owner and UUID primary key. Validation hooks
are for pre-write checks; atomic business invariants require constraints
or a custom transactional operation.

## Remaining milestones

- Verify the prototype against real PostgreSQL and the pinned Rust dependencies.
- Replace temporary feature gating only after SQLx cache regeneration.
- Add typed configuration, structured errors and reusable validation extractors.
- Add cookie sessions with CSRF protection, logout/revocation, and rate limits;
  keep existing bearer contracts until the Angular migration is coordinated.
- Support ranking-specific composite keys and upsert in the macro before
  migrating ranking routes. The existing bulk transaction logic is now
  repository-owned.
- Add full HTTP integration tests for generated routes, validation and auth.
- Add resource scaffolding only once the reference resource is stable.
