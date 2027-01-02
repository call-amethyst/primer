# Primer

Primer helps a VALORANT team schedule scrims, review Premier games and plan five-player lineups. The Angular app talks to a Rust API built with Axum and SQLx. PostgreSQL stores the team's data. Manual games and lineup planning work without a provider key.

[Local setup](#local-setup) · [Premier sync](#premier-sync) · [History](#round-history-and-competitive-learning) · [Schedule](#schedule-and-attendance) · [Lineups](#planning-a-five-player-lineup) · [Spreadsheet import](#private-spreadsheet-import) · [Training](#training-the-lineup-scorer) · [Development](#development)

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

## Round history and competitive learning

### Test the WIP in Team Hub

1. Set `HENRIK_API_KEY` and `PRIMER_PREMIER_REGION=eu` in the ignored root `.env`. Keep your existing Premier team ID for team imports. Competitive imports can run without a team ID. Use a single API instance with the key. Start the stack with `docker compose up -d --build`.
2. Sign in as an admin at [Analyse](http://localhost:4200/history). Select **Ranked aktivieren** for a consenting player. Check the prefilled Riot ID including its tag, confirm the account and select **Import starten**. An existing verified Premier link is reused. New links also apply to future Premier scoreboards. Existing links cannot be overwritten through this page.
3. Watch the queue and per-agent round totals. **Jetzt synchronisieren** requests a fresh poll and releases retries. The display refreshes every 15 seconds. **Import beenden** stops competitive collection, removes personal associations and drops games that no other opted-in player uses. A player can stop their own import. The Premier link remains.
4. Open **Matches** and choose an imported Premier game. Pick a numbered round to read its result, available kill timeline and discussion. Post a comment, then select **Alle** to see it alongside general comments. Edits keep the original round. Competitive games stay out of team matches.
5. In **Teamcomp**, generate twice with identical choices and automatic tuning on and off. Check the experience adjustments on individual picks and expand **Teamdaten und Modell** for the selected map. Locks and exclusions apply in both runs.

To pause for an update, use `docker compose stop api` and leave the database volume in place. Allow a minute for the provider window to reset before restarting with `docker compose up -d --build api`. PostgreSQL retains the discovery cursor and outstanding jobs. Account history resumes from a saved offset and ignores games already processed. **Import beenden** deletes data and is not a pause control.

### Data and scoring

The migration automatically starts an archive scan for existing opt-ins. New opt-ins get the same scan. Stored matches have separate archive and recent cursors. Hourly polls stop at a full page with no new IDs. Archive discovery walks past known pages in batches of 20 until a short or empty page. A repeated page head triggers a retry. There is no local match-count or date cutoff. Coverage depends on what the provider returns. **Analyse** shows the oldest successfully imported Ranked game for each player. Archive discovery can finish while reports are still pending or retrying.

The worker deduplicates shared match IDs. It uses a persistent PostgreSQL queue. Completed Premier match imports reuse their timeline when valid. Older Premier scoreboards are backfilled first. Incomplete or unavailable details are retried after six hours. Transport errors, HTTP 408 and server errors are retried after two minutes. A failed discovery poll does not discard queued games. The worker also scans v4 PC competitive pages of ten independently, including for previously completed imports. A full account scan continues through known pages. Subsequent hourly scans stop on a known page. Eligible summaries without full reports create single-match jobs. Both indexes share one queue and require account membership and Ranked validation before saving results. Check `docker compose logs -f api` for `History batch` counts. One process-wide gate spaces HenrikDev requests by at least 2.01 seconds and honors HTTP 429 backoff without moving that game to the six-hour retry queue. Keep other clients off the same key during a backfill.

For each player in `GET /api/v1/history`, `archive_page` tracks stored history and `bulk_offset` tracks account history from zero. A null cursor means that scan is idle. Check `problem` for discovery failures. Compare `games` (validated reports) and `pending` (outstanding IDs, including `retrying`) before comparing against an external tracker. Both provider lists can have gaps.

Stored events use team colours and agent names. Team members can see aggregate competitive profiles. Raw responses, remote player names and opponent PUUIDs are not stored. A verified account link contains the consenting player's PUUID.

With automatic tuning, each competitive match contributes one round-win fraction. Personal and pooled competitive signals and the in-app ridge fit give games half their weight every 180 days. A 360-day-old game counts for a quarter of a fresh one. Displayed game totals remain raw counts. Personal evidence counts twice on the selected map. The model shrinks the player's result toward 50% with eight neutral games and the map-wide agent result with 24. The combined adjustment is limited to ±20 experience points before applying the strategy's experience weight.

At 40 complete competitive games on a map, ridge regression fits differences in the two sides' ability coverage to their round margin. Only enabled capabilities participate. The newest fifth of games is reserved for validation. The model must reduce squared error by over 2% compared with predicting an even split. After passing validation the model refits on all eligible games. Its adjustments are capped at ±10 percentage points, with the combined team and competitive adjustment limited to ±40%. This is a ranking heuristic. A passing validation check does not demonstrate that a recommended lineup will increase the team's win rate.

The backend recomputes these estimates during generation. The separate Python trainer is optional.

### Authenticated endpoints under `/api/v1`

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/history` | Queue, source status and team-visible aggregate profiles |
| PUT | `/history/players/{id}` | Admin confirmation with `{"confirmed":true,"riot_id":"Name#TAG"}`. Use null for an existing link |
| DELETE | `/history/players/{id}` | Stop competitive sync as that player or an admin |
| PUT | `/history/sync` | Admin poll and retry request |
| GET | `/matches/{id}/rounds` | Ordered Premier rounds |
| POST | `/matches/{id}/comments` | Include an optional one-based `round_number` alongside `content` |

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
  propagate into Primer. Removing the team ID stops new Premier discovery. Remove the key to stop all history requests.
- The provider boundary lives in backend/src/premier/mod.rs. Only henrik.rs
  handles HenrikDev routes, response envelopes and JSON field names.
  The HTTP client rejects redirects, times out after 25 seconds and limits
  the response to 16 MiB. The database queries live in repository.rs.
- With a disposable PostgreSQL DATABASE_URL, run
  `cd backend && SQLX_OFFLINE=true cargo test --locked premier` for fixture
  and transactional tests. These tests do not call HenrikDev.

## Planning a five-player lineup

1. Each player opens **Rankings → Global** and rates their agents. A map rating takes precedence, including “Noch nie gespielt”. Clearing a map rating restores the global choice.
2. Captains, coaches and admins open **Teamcomp** and choose a map and five players. Starting from **Spielplan** shows each teammate’s reply and uses the event map when known. All enabled teammates can be selected before or after they reply, including those who decline.
3. Lock any required picks, ban unwanted agents and calculate. The default pool includes only MAIN and GOOD. Average, unrated and emergency picks each require opting in. Explicit locks override all personal ratings, including NOT_PLAYED. Automatic picks always exclude NOT_PLAYED. Bans, distinct agents and strategy constraints apply to both.
4. Compare up to five distinct agent sets. To evaluate a specific lineup, lock all five picks. Name and save a result to share it with everyone on the team. A saved lineup is a snapshot. Recalculate after attendance or preference changes.

### Roles and preferred pairs

**Teamcomp → Rollen & Duos** sets hard limits, including for locked picks. New map defaults allow one or two controllers and one or two duelists. Initiators and sentinels each have a range of zero to two. The role is the agent's class, independent of individual smoke or entry ratings. Existing presets retain their limits. With a maximum of one controller, Viper and Harbor are excluded. Set the maximum to two to pair either with Omen, Clove, Brimstone, Astra or Miks. Two wall controllers alone cannot cover the primary smoke slot, even when locked. Map exclusions still apply.

The profile exposes tactical_roles alongside agent_roles. The tactical groups follow the [viewer summary of the SC guide](https://www.youtube.com/watch?v=XQ45SQyh5Io&lc=UgyUMQ9hAUV4UD1Gv7h4AaABAg). Hush was unlisted and uses Flex. After equal score, comfort and experience, the solver prefers more distinct jobs across movement, information, support and wall smokes. Hybrids retain their individual ability ratings.

Select two players, then choose **Double Dash** to fill Jett and Waylay or select two agents manually. Click **Duo hinzufügen** and save a named strategy for this map. The two players can swap those agents. Substituting either player removes the bonus. Use locks if a specific player must take a particular agent. Each rule adds 1–10 points with a combined cap of ten.

API clients send first_user and second_user as distinct Primer UUIDs alongside first, second and bonus in each duo. Existing strategies keep their saved weights. Old agent-only bonuses are ignored when loading a strategy. Add them again with players. **Map-Standard** loads the new weights.

### Automatic tuning

The optional [offline trainer](#training-the-lineup-scorer) learns a second, bounded lineup score from broader Premier and competitive history. It runs locally and leaves team history separate.

With auto_tune enabled (the default), each generation compares complete five-agent lineups in our wins and losses on this map. It uses current map ratings and your capability targets to measure how much of each target each past lineup covered, capped at 100%. Draws, future games, archived matches and incomplete lineups are excluded. This comparison works even when individual accounts are unlinked.

For each capability, the difference in mean coverage in percentage points is multiplied by n / (n + 4), where n is the smaller win or loss count. This gives a relative priority adjustment bounded to ±40%. For example, 80% versus 60% coverage with four wins and six losses increases that skill's priority by 10%. Without both wins and losses it stays unchanged. The solver reports sample counts and adjustments and leaves saved values, disabled priorities, role limits, locks, eligibility and minimums intact. Switching off auto_tune restores manual priorities. Linked player experience and pair records have separate weights.

These comparisons reflect correlations within this team's history. Opponent strength and patch changes can also affect outcomes.

### How to tune a map

**Map-Fokus** starts with two strengths per map. Smoke gets a small additional weight when it is outside those strengths. Other skills start at zero priority. Existing presets keep their priorities. Start from **Map-Standard** for the focused defaults. Use the strategy's excluded agent list to persist bans for the map. The profile also returns unavailable agents. Miks is always unavailable on Breeze, including manual locks.

Coaches can set LineUp (Damage) and Deafen separately. Both start at zero. Info shortcuts set passive flank watch to 50 and forward recon to 100. Any integer from 0 to 100 can be entered.

The defaults are starting estimates. Save named strategies for alternatives. Each of the 18 capabilities has a required minimum across the five picks, a target where extra coverage stops helping, a minimum for the strongest specialist and a relative priority from 0 to 10. A priority of zero skips scoring for that skill. Its minimum and specialist constraints still apply.

For example, set smoke minimum to 100 and target to 150. Two agents rated 50 satisfy the minimum together. Add a specialist requirement of 80 to require one strong smoker. If there are no results, check the eligible pools, overlapping picks and minimums before widening player preferences.

The Rust solver uses dynamic programming over agent sets and assignments that affect duo scoring. It only merges equivalent partial lineups. Complete sets are scored with these default relative weights.

| Factor | Weight | Evidence |
| --- | ---: | --- |
| Comfort | 15 | Average player ranking score |
| Coverage | 50 | Priority-weighted share of each capability target met |
| Experience | 10 | Linked player picks, doubled on this map and doubled again within the last 90 days, with diminishing returns |
| Familiarity | 25 | Shared practice on the selected map with these exact player–agent assignments |
| Pair outcomes | 0 | Average of ten pair scores from our completed, unarchived matches on this map |

Comfort uses a quadratic curve before averaging the five picks. MAIN scores 100, GOOD 56, AVERAGE 25, unrated 14, BAD 6 and NOT_PLAYED 0. With other factors equal, a main plus an average pick beats two good picks (125 vs 112), but a main plus a bad pick does not (106 vs 112). Eligibility, explicit locks and the strategy’s comfort weight still apply.

Shared practice counts a team match twice and a same-side competitive game once, regardless of outcome. Each pair earns a fraction `units / (units + 10)`, averaged across the ten pairs. Five team matches or ten ranked games earn half credit for that pair. The curve keeps rewarding additional games with diminishing returns. Opponents and unlinked accounts do not count. Use **Map-Standard** to opt into these experimental defaults. Saved strategies retain their weights.

Historical pair scores distinguish who played each agent, even when a manual bonus allows swaps. Both players need linked accounts on the scoreboard. Each pair starts at 50 with four neutral games. Its score is 100 × (wins + half the draws + 2) / (games + 4), rounded down. One win yields 60. A pair with no matches stays at 50. Expand **Duos** on a result for the actual records and bonuses. Shared results reflect the entire lineup and opposition, so they cannot establish that a duo caused a win.

Scores compare options under the same settings. They do not predict win probability.

### Coach reviews

Coaches and admins can edit global baselines in **Teamcomp → Fähigkeiten**. The initial matrix uses the team's spreadsheet plus estimates for the additional skills. All ratings use a 0–100 scale.

Choose a past imported match to rate one of our actual picks on that map. The scoreboard establishes who played which agent. It does not record flash effectiveness, stall time or similar utility outcomes. Use the match review to supply that evidence.

Each agent and skill has one shared observation per match. Editing it replaces the previous observation. The map value is the rounded average of two copies of the global baseline and all applicable reviews. With a baseline of 100 and three reviews of 60, the map value is 76. Without reviews, it stays at 100. Archived matches are excluded.

## Private spreadsheet import

The optional script targets the Spieltage workbook's Datenquelle layout. Install openpyxl in a local Python environment. First validate without writing to the database.

```sh
python3 scripts/import-rankings.py /private/Spieltage.xlsx
```

Create a local JSON object mapping every populated player column heading to its verified Primer user UUID. Keep both files outside the repository. Check the target database and mappings before importing.

```sh
python3 scripts/import-rankings.py /private/Spieltage.xlsx --mapping /private/users.json \
  | docker compose exec -T db psql -v ON_ERROR_STOP=1 -U app -d app
```

The transaction fills missing global rankings only. It preserves existing global and map ratings.

### REST endpoints

Use the authenticated /api/v1 prefix.

| Method | Path | Purpose |
| --- | --- | --- |
| GET | /global-rankings | Own global ratings |
| PUT, DELETE | /global-rankings/{agent} | Set or clear one rating |
| GET | /compositions/{map}/profile | Agent roles, defaults, named strategies and effective capability values with sample counts |
| PUT | /compositions/{map}/strategies | Save a named strategy |
| DELETE | /compositions/{map}/strategies/{name} | Remove a strategy |
| PUT | /compositions/capabilities | Set agent, skill and value. Include match_id for a review |
| POST | /compositions/generate | Supply map, five players with user_id and optional lock, and the profile defaults or a custom strategy |
| GET, POST | /compositions | List saved lineups or provide a name and a generation request with all picks locked for revalidation |
| DELETE | /compositions/{id} | Remove a saved lineup |

## Training the lineup scorer

This tool runs locally. It reads completed Premier and competitive reports from HenrikDev into a separate SQLite cache. Imported training games never become Primer matches. The API can score lineups without Python or a provider key.

### Collect

From the repository root, use Python 3.11 or newer.

```sh
python3 -m venv .training/venv
. .training/venv/bin/activate
python -m pip install -r trainer/requirements.txt
```

The collector reads the existing root .env file. Exported variables take precedence. Configure HENRIK_API_KEY and PRIMER_PREMIER_REGION (eu for France). By default it reads PRIMER_PREMIER_TEAM_ID. To broaden coverage, add any of the following sources that you have permission to use under the [provider terms](https://github.com/Henrik-3/unofficial-valorant-api).

- PRIMER_TRAIN_TEAMS is a comma-separated list of Premier team UUIDs. It replaces the default team for this collector only.
- PRIMER_TRAIN_PUUIDS is a comma-separated list of consenting players' Riot PUUIDs. These are different from Primer user UUIDs. The collector requests up to 25 pages of 20 stored competitive matches per player by default. Overlapping matches cost one detail request.
- Optionally pass --ids /private/matches.txt with one authorized Riot match UUID per line. This also works without configuring any discovery source.

```sh
python trainer/collect.py --pages 25 --requests 1000
```

The request budget includes discovery, detail downloads and retries. The offline collector has a separate limiter. Stop the API before using the same key for the collector. Wait one minute between clients. Use `--exclusive` for up to 29 requests per minute when no other client is using the key.

Discovery queues match IDs before downloading reports. An interrupted discovery pass can be rerun. Use a request budget larger than the discovery pass. After reaching the request cap, drain remaining IDs without repeating discovery.

```sh
python trainer/collect.py --resume --requests 1000
```

Timing and completed IDs persist across runs. HTTP 429 honors Retry-After or waits 61 seconds. Transient errors get up to five attempts. A failed request stays pending. HTTP 404, unsupported games and draws are marked excluded. Inconsistent reports are marked invalid. Review the counts before training. Provider history may be incomplete. A single Premier team may supply too few games. Do not expect a particular sample count.

The hidden .training directory contains the SQLite cache and report. It stores match UUID, time, map, queue, both compositions and winner. Player names, PUUIDs, raw reports and keys are omitted. Keep the cache private. Delete .training/games.sqlite with the collector stopped to reset the dataset.

### Fit and activate

```sh
python trainer/fit.py --queue both --publish
docker compose up -d --build api
```

If the API already runs with the updated Compose configuration, use `docker compose restart api` after publishing. For native Rust set PRIMER_COMPOSITION_MODEL to the absolute path to backend/.training/model.json. Each process loads the export once, on first use. Move the file away and restart to roll back. The two hidden directories are ignored by Git.

Omit --publish for evaluation only. The report in .training/report.json gives split sizes, candidate losses, the selected model and accepted maps. Try --queue premier when there is enough Premier history. The default pools both queues. Competitive results may transfer poorly to coordinated Premier games. Use --queue competitive for that queue alone. Keep a consistent policy across runs to avoid selecting on the test set.

**Teamcomp** shows the estimator when a supported map has a model and automatic tuning is enabled. Each supported lineup shows its signed adjustment. A missing, unsupported or invalid export leaves the ordinary solver in place. A failed training run leaves the previous export untouched. A successful publish replaces the entire previous export with just the passing maps.

### What the trainer learns

- A game is one observation with two five-agent sides. The target is which side won. Inputs are agent presence, map and agent-by-map interactions. Both sides use the same scoring function. Their score difference predicts the outcome. Swapping sides reverses that difference.
- The collector checks IDs, queue, timestamps, distinct players, complete lineups and round scores. It drops games where neither side won 13 rounds. Training skips maps and agents outside Primer's supported set.
- With at least 200 supported matches, chronological splits reserve approximately 70% for fitting, 15% for early stopping and model selection, and the newest 15% for testing. Equal timestamps stay together.
- The trainer fits regularized logistic regression and a neural network with 32 and 16 hidden units. It selects the lower validation log loss. The selected model must beat neutral predictions. Each map requires at least 60 training games and 20 supported test games. Each agent needs at least five training appearances there. The rounded model must improve map test log loss on 50/50 by at least 0.002. These thresholds do not establish statistical significance.
- Each lineup's strength is centered on historical training sides for its map, multiplied by six, rounded and clipped to ±5 points. The export precomputes this table so the solver never runs a neural network in the search loop. Unsupported lineups receive no adjustment. Team reviews, explicit locks, player-specific duos and historical team tuning still run separately. Ability minimums and role limits remain hard constraints.
- Composition alone cannot separate player skill, patch effects and opponent strength. The adjustment is a ranking signal. It is not a forecast of the team's win probability or evidence that a specific pick caused a win.

Run the offline test suite with `python -m unittest discover -s trainer -v`.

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
