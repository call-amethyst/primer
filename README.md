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

See [lineup planning](COMPOSITIONS.md) and [training](trainer/README.md).

## Premier sync

The Rust API runs a single-team worker. It is off when PRIMER_PREMIER_TEAM_ID
is empty. Manual matches, scrims and comments work without an API key.

### Setup

1. Obtain a HenrikDev key for the intended use and confirm consent for the
   match data you import. Review [the provider's terms](https://github.com/Henrik-3/unofficial-valorant-api)
   and [Riot's VALORANT policies](https://developer.riotgames.com/docs/valorant).
   Use an isolated test database first. The first run imports all completed
   games returned by the team's default history.
2. Set `HENRIK_API_KEY` in the ignored **repository root** .env file.
   Keep the key out of Git and the Angular app. France uses the EU region.
   From the root with Node 22 or newer, run the lookup.

   ```sh
   node --env-file=.env scripts/find-premier.mjs
   ```

   The lookup defaults to Prime Shark #PRME. If the in-game
   name differs, append the exact name and tag as two separate arguments
   (for example `"Team Name" TAG`). For another region, set PRIMER_PREMIER_REGION
   before running. The helper uses HenrikDev's regional team lookup. It never
   edits files, fetches player histories or enables the worker.
3. Check the returned team name, tag and creation date. Copy the two printed
   settings into the same .env file. Use the team UUID, not a player PUUID.
   The final configuration uses three values.

   ```dotenv
   PRIMER_PREMIER_TEAM_ID=your-team-uuid
   PRIMER_PREMIER_REGION=eu
   HENRIK_API_KEY=your-key
   ```

4. Run `docker compose up -d --build api` and `docker compose logs -f api`.
   The API runs migrations automatically. Use one worker-enabled instance.
   Outside Docker, export the same environment variables. Restart the API
   after changing settings. The worker reuses a single HTTPS client.
5. With a valid bearer token, call `GET /api/v1/matches`. Check the
   `rounds_for` and `rounds_against` fields, then use the Primer UUID in
   `GET /api/v1/matches/{id}` for the scoreboard. Each row includes the
   agent, kills, deaths, assists, total score and damage. Imported game
   details are read-only. Comments and archiving remain available.

## Schedule and attendance

With the same bearer token, call `GET /api/v1/schedule?limit=50&offset=0`.
Results are sorted by start time and UUID. Use the returned `id` for attendance.
A manually scheduled match uses its existing match UUID. A Premier window has
its own Primer UUID because one window can produce zero or more games.

| Request under `/api/v1/schedule/{id}/attendance` | Result |
| --- | --- |
| GET | All enabled teammates, each with a user ID, name and nullable status |
| PUT with `{"status":"available"}` | Create or replace your own response |
| DELETE | Clear your own response |

The three accepted statuses are `available`, `unknown` and `unavailable`.
A null status means no response. Successful writes return 204. No request
accepts a user ID as the owner. The list includes `my_status` for the caller.
Any enabled account can answer, including substitutes and coaches. An answer
does not assign a player to the lineup. Past, archived, cancelled or missing
events return 404 on attendance routes. Responses close at the scheduled start.

Schedule a manual scrim or match with the existing match endpoints and a future
`played_at`. These work even when Premier sync is disabled.

### Premier windows

The worker reads `/valorant/v1/premier/{team_uuid}`, verifies the team ID and
uses its placement conference to filter `/valorant/v1/premier/seasons/{region}`.
It joins scheduled slots to event definitions by event UUID. Practice
(SCRIM or PRACTICE), league and tournament slots appear as `practice`, `normal`
and `playoff` with `premier: true`. Only explicitly identified slots are shown.
A tournament window does not guarantee qualification. The opponent is unknown
and a map is shown only when the provider supplies one recognized map.

A successful refresh replaces the single team's future windows in a transaction.
The team, event UUID and start time identify a slot. Refreshing its map or end
time keeps answers. A changed start time requires a fresh answer. Withdrawn
slots are hidden and keep their answers if reinstated. Failed requests leave
the last schedule intact. Disabling sync stops refreshes and cached windows
age out at their start times.

### Optional account links

Before the first import, register verified, consenting team members in
PostgreSQL. To run migrations first, start the API with no team ID configured.
Use a trusted database session and replace both placeholders.

```sql
INSERT INTO premier_links (user_id, puuid)
VALUES ('primer-user-uuid', 'verified-riot-puuid');
```

Only enabled, linked players on the configured side become match participants.
Other rows are labelled by agent. The worker discards remote player names,
tags, unlinked PUUIDs and raw responses. No linkage by editable Riot name.
New links apply to future imports. Existing scoreboards are snapshots.

### Behavior and troubleshooting

- On startup and 15 minutes after each run, the adapter also requests
  `/valorant/v1/premier/{team_uuid}/history`. League entries become normal
  matches and tournament entries become playoffs. No personal histories.
- Unknown IDs are requested from `/valorant/v4/match/{region}/{match_id}`
  at least three seconds apart. Each game must be completed, have an allowed
  Premier queue, the expected match ID, exactly one matching Premier roster,
  a known map, consistent scores and two five-player lineups.
- The match, participants and scoreboard are inserted in one transaction.
  A unique Riot match ID protects against duplicate and archived imports.
  Manually entered games without that ID are never guessed or merged.
- HTTP 401/403 indicates a key or permission problem. Rate limits and network
  failures stop the pass until the next interval. Missing, malformed and
  incomplete matches are retried on later passes. No upstream deletions
  propagate into Primer. Removing the team ID stops future imports.
- The provider boundary lives in backend/src/premier/mod.rs. Only henrik.rs
  handles HenrikDev routes, response envelopes and JSON field names.
  The HTTP client rejects redirects, times out after 25 seconds and limits
  the response to 16 MiB. The database queries live in repository.rs.
- With a disposable PostgreSQL DATABASE_URL, run
  `cd backend && SQLX_OFFLINE=true cargo test --locked premier` for fixture
  and transactional tests. These tests do not call HenrikDev.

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
