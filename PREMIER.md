# Premier autosync

The Rust API runs a single-team worker. It is off when PRIMER_PREMIER_TEAM_ID
is empty. Manual matches, scrims and comments work without an API key.

## Setup

1. Obtain a HenrikDev key for the intended use and confirm consent for the
   match data you import. Review [the provider's terms](https://github.com/Henrik-3/unofficial-valorant-api)
   and [Riot's VALORANT policies](https://developer.riotgames.com/docs/valorant).
   Use an isolated test database first. The first run imports all completed
   games returned by the team's default history.
2. Set `HENRIK_API_KEY` in the ignored **repository root** .env file.
   Keep the key out of Git and the Angular app. France uses the EU region.
   From the root with Node 22 or newer, run:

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
   The final configuration looks like this:
2. Find the exact Premier team UUID. Use the [Premier lookup](https://docs.henrikdev.xyz/valorant/api-reference/premier)
   by team name and tag. Verify the roster, region and team before enabling sync.
   For example, with the key already in a local shell variable, use
   `printf 'Authorization: %s\n' "$HENRIK_API_KEY" | curl -qfsS -H @- 'https://api.henrikdev.xyz/valorant/v1/premier/Prime%20Sharks/PRME'`.
   The example uses the display name in the app. A player PUUID is not a team UUID.
3. For local Compose, put these in the ignored **repository root** .env file.
   Replace all example values. Keep secrets out of Git and the Angular app.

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
=======
4. Run `docker compose up -d --build` and `docker compose logs -f api`.
   The API runs migrations automatically. Use one worker-enabled instance.
   Outside Docker, export the same environment variables and install curl
   with HTTPS support. Restart the API after changing settings.
5. In **Matches**, refresh the list. Open a Premier game to view both teams,
   K/D/A, average combat score and damage per round. Archived games remain
   accessible by Primer UUID. Comments and archiving work normally.
   Imported game details are read-only.
>>>>>>> f0bbe69 (feat(matches): show Premier results and KDA with setup instructions)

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

## Optional account links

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

## Behavior and troubleshooting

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
