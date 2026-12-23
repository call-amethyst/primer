# Angular team hub

Run the API and frontend from this branch together. The login flow now loads
`GET /api/v1/team` after authentication. It returns the caller's permissions
and active teammate IDs and display names. The full account directory is still
admin-only. The API applies migrations on startup. See the [composition guide](COMPOSITIONS.md) for rankings and team planning.

## Try it locally

1. Use a disposable development database. The regular Compose stack uses its
   own volume, separate from the temporary UI stack. The existing Compose file
   publishes the development database and API on all interfaces, so run on a
   trusted development machine. From the repository root run
   `docker compose up -d --build` and watch
   `docker compose logs -f api` until the API starts.
2. On a new database run
   `docker compose exec -T db psql -U app -d app -v ON_ERROR_STOP=1 < backend/bootstrap.sql`.
   Keep the one-time invitation private. Existing accounts can sign in directly.
3. Open http://localhost:4200/login and use **Einladung einlösen** for a
   new account. Use a test Primer password. A failed login should keep the
   Riot ID and display an error beneath the password.
4. An admin can invite a player under **Team**. Use another window to
   register them. Check that the player sees matches and rankings without
   admin navigation. Try editing and deleting comments as both users.
   After access changes sign in again to reload permissions and names.
5. Under **Rankings**, select a map and an agent. Rate the agent, change
   maps, return and check the rating. Reset removes the rating. The existing
   five backend levels determine sorting. Within a level, agents sort by name.

The browser keeps tokens in memory. Reloading or logging out clears the local
session. The API has no server-side sign-out endpoint. The app rotates tokens
on a 401 and never sends them to the artwork provider. Images come from
https://valorant-api.com and https://media.valorant-api.com. Names remain
usable when artwork is missing or the provider is unreachable.

## Developer panel

Copy your account UUID from **Team** as an admin or ask your administrator.
Set `PRIMER_DEV_USER_IDS` to a comma-separated list of account UUIDs in the
API environment. For Compose, put it in the root .env file, recreate the API
with `docker compose up -d api`, then sign in again. The default is empty.
This does not grant any team permissions. The panel only shows the last 40
authenticated API calls in this tab, with UUIDs masked, no query strings,
no headers and no bodies. It is a display preference, not an audit log.

## Checks

From frontend/ run `npm ci`, `npm run build` and `npm test -- --watch=false`.
From backend/ run `cargo test --workspace --locked` with DATABASE_URL set to a
disposable PostgreSQL instance that permits creating test databases.
