# Primer

Primer helps a VALORANT team schedule scrims, review Premier games and plan five-player lineups. The Angular app talks to a Rust API built with Axum and SQLx. PostgreSQL stores the team's data. Manual games and lineup planning work without a provider key.

## Local setup

Use Docker Compose on a trusted development machine. The development stack publishes ports 4200, 3000 and 5432 and uses sample database credentials. Keep secrets in the ignored root `.env` file.

```sh
git clone https://github.com/call-amethyst/primer.git
cd primer
docker compose up -d --build
docker compose logs -f api
```

Wait for the API to apply migrations and start. On a fresh database, run the following command once and keep the invitation private.

```sh
docker compose exec -T db psql -v ON_ERROR_STOP=1 -U app -d app < backend/bootstrap.sql
```

### Team Hub

These steps use the Team Hub frontend. If your checkout still has the starter UI, use the API documentation under [Development](#development).

1. Open [login](http://localhost:4200/login) and select **Einladung einlösen**. Use a separate Primer password. Existing users can sign in directly.
2. As an admin, invite another player under **Team**. Use a separate browser window to redeem the invitation. Sign in again after changing roles to refresh permissions.
3. Check that the player sees rankings and matches without the admin directory. Create a scrim with an unknown opponent, then try posting and editing a comment. Everyone on the team can read the discussion.
4. Rate an agent under **Rankings**, switch maps and return. Clear a map override to check that the global rating applies again.

Sessions live in memory. Refreshing the page or logging out clears the local tokens. The client rotates tokens on a 401. It sends no Primer credentials to the artwork providers at valorant-api.com and media.valorant-api.com.

To enable the developer panel, set `PRIMER_DEV_USER_IDS` to comma-separated Primer account UUIDs in `.env`. Run `docker compose up -d api` and sign in again. The default list is empty. This grants no additional team permissions. The panel shows the last 40 authenticated calls in this tab with masked UUIDs and omits query strings, headers and bodies.

See [Premier sync](PREMIER.md), [lineup planning](COMPOSITIONS.md) and [training](trainer/README.md).

## Development

Edit Angular under `frontend/src` and Rust under `backend/src`. Both development servers watch for changes. Angular proxies relative `/api` requests to `http://api:3000`. Use `localhost:5432` for PostgreSQL from the host and `db:5432` inside Compose. Stop the stack with `docker compose down` to keep the database volume.

The API uses `/api/auth` for authentication and `/api/v1` for team resources. In debug builds, open [Swagger UI](http://localhost:3000/swagger-ui) or [OpenAPI JSON](http://localhost:3000/api-docs/openapi.json). After login, use a bearer token with `GET /api/v1/team` to check permissions and teammate IDs.

Install Node.js, npm and Rust with rustfmt and Clippy on the host. Install the hooks from the repository root and use Conventional Commits such as `feat(matches): filter games by season`.

```sh
npm ci
npx lefthook install
(cd frontend && npm ci && npm run build && npm test -- --watch=false)
```

Set `DATABASE_URL` to a disposable PostgreSQL instance with permission to create test databases. SQLx uses cached query metadata for offline builds. Integration tests still need PostgreSQL.

```sh
cd backend
export SQLX_OFFLINE=true
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --locked --all-targets
```

## Contributing

Issues and pull requests are welcome. Please describe the change and verify the relevant formatting and build checks before opening a pull request. By contributing, you confirm you have the right to submit the code under the project's license. Contributor licensing and ownership arrangements should be agreed on by the project maintainers before accepting substantial outside contributions.

## License and attribution

Primer is licensed under the **[MIT License](LICENSE.md)**.

You may use, modify, redistribute, sublicense, and sell copies of the software, including for commercial purposes. The condition is that you **keep the copyright notice and MIT permission notice** in copies or substantial portions of the software.

Copyright © 2026 **Call-Amethyst and Luhplus**.

MIT does not require visible credit in a product's user interface or documentation. Third-party libraries and assets retain their own licenses.
