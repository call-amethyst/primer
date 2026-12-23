# Planning a five-player lineup

Run the [team hub](TEAM-HUB.md) and API together. Startup applies the new migration. Existing map rankings stay in place.

1. Each player opens **Rankings → Global** and rates their agents. A map rating takes precedence, including “Noch nie gespielt”. Clearing a map rating restores the global choice.
2. Captains, coaches and admins open **Teamcomp** and choose a map and five players. Starting from **Spielplan** restricts the pool to confirmed attendees and uses the event map when known.
3. Lock any required picks, ban unwanted agents and calculate. The default pool includes only MAIN and GOOD. Average, unrated and emergency picks each require opting in. NOT_PLAYED always excludes the agent, even for a lock.
4. Compare up to five distinct agent sets. To evaluate a specific lineup, lock all five picks. Name and save a result to share it with everyone on the team. A saved lineup is a snapshot. Recalculate after attendance or preference changes.

## Roles and preferred pairs

**Teamcomp → Rollen und Synergien** sets hard limits, including for locked picks. New map defaults require exactly one controller and one or two duelists. Initiators and sentinels each have a range of zero to two. The role is the agent's class, independent of individual smoke or entry ratings. To play double controller set the controller maximum to two.

Jett and Waylay start with a five-point Double Dash bonus. Any preferred pair can earn 1–10 points, in either order. The combined bonus is capped at ten points. It never makes a banned or ineligible pick valid. Remove a pair to drop its bonus. To guarantee a duo, lock both agents to eligible players. Save a named strategy to reuse these settings on the map.

Previously saved strategies keep unrestricted roles, no preferred pairs and zero weight for pair outcomes. Choose **Map-Standard** to start with the new settings or edit an existing strategy and save it.

## How to tune a map

The defaults are starting estimates. Save named strategies for alternatives. Each of the 16 capabilities has a required minimum across the five picks, a target where extra coverage stops helping, a minimum for the strongest specialist and a relative priority from 0 to 10. A priority of zero skips scoring for that skill. Its minimum and specialist constraints still apply.

For example, set smoke minimum to 100 and target to 150. Two agents rated 50 satisfy the minimum together. Add a specialist requirement of 80 to require one strong smoker. If there are no results, check the eligible pools, overlapping picks and minimums before widening player preferences.

The Rust solver uses dynamic programming over distinct agent sets and the weakest player rating. For each state it keeps the best combined comfort and experience. Complete sets are scored with these default relative weights.

| Factor | Weight | Evidence |
| --- | ---: | --- |
| Comfort | 45 | Player rankings, with an additional penalty below GOOD for the least comfortable player |
| Coverage | 40 | Priority-weighted share of each capability target met |
| Experience | 10 | Linked player picks, doubled on this map and doubled again within the last 90 days, with diminishing returns |
| Familiarity | 5 | How often the team picked each pair on this map, capped at five games per pair |
| Pair outcomes | 10 | Average of ten pair scores from our completed, unarchived matches on this map |

Each pair starts at 50 with four neutral games. Its score is 100 × (wins + half the draws + 2) / (games + 4), rounded down. One win yields 60. A pair with no matches stays at 50. Expand **Duos** on a result for the actual records and bonuses. Shared results reflect the entire lineup and opposition, so they cannot establish that a duo caused a win.

Scores compare options under the same settings. They do not predict win probability.

## Coach reviews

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

## REST endpoints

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
