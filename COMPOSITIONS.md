# Planning a five-player lineup

Use a matching Team Hub frontend with this API. Startup applies the new migration. Existing map rankings stay in place.

1. Each player opens **Rankings → Global** and rates their agents. A map rating takes precedence, including “Noch nie gespielt”. Clearing a map rating restores the global choice.
2. Captains, coaches and admins open **Teamcomp** and choose a map and five players. Starting from **Spielplan** shows each teammate’s reply and uses the event map when known. All enabled teammates can be selected before or after they reply, including those who decline.
3. Lock any required picks, ban unwanted agents and calculate. The default pool includes only MAIN and GOOD. Average, unrated and emergency picks each require opting in. Explicit locks override all personal ratings, including NOT_PLAYED. Automatic picks always exclude NOT_PLAYED. Bans, distinct agents and strategy constraints apply to both.
4. Compare up to five distinct agent sets. To evaluate a specific lineup, lock all five picks. Name and save a result to share it with everyone on the team. A saved lineup is a snapshot. Recalculate after attendance or preference changes.

## Roles and preferred pairs

**Teamcomp → Rollen & Duos** sets hard limits, including for locked picks. New map defaults allow one or two controllers and one or two duelists. Initiators and sentinels each have a range of zero to two. The role is the agent's class, independent of individual smoke or entry ratings. Existing presets retain their limits. With a maximum of one controller, Viper and Harbor are excluded. Set the maximum to two to pair either with Omen, Clove, Brimstone, Astra or Miks. Two wall controllers alone cannot cover the primary smoke slot, even when locked. Map exclusions still apply.

The profile exposes tactical_roles alongside agent_roles. The tactical groups follow the [viewer summary of the SC guide](https://www.youtube.com/watch?v=XQ45SQyh5Io&lc=UgyUMQ9hAUV4UD1Gv7h4AaABAg). Hush was unlisted and uses Flex. After equal score, comfort and experience, the solver prefers more distinct jobs across movement, information, support and wall smokes. Hybrids retain their individual ability ratings.

Select two players, then choose **Double Dash** to fill Jett and Waylay or select two agents manually. Click **Duo hinzufügen** and save a named strategy for this map. The two players can swap those agents. Substituting either player removes the bonus. Use locks if a specific player must take a particular agent. Each rule adds 1–10 points with a combined cap of ten.

API clients send first_user and second_user as distinct Primer UUIDs alongside first, second and bonus in each duo. Existing strategies keep their saved weights. Old agent-only bonuses are ignored when loading a strategy. Add them again with players. **Map-Standard** loads the new weights.

## Automatic tuning

The optional [offline trainer](trainer/README.md) learns a second, bounded lineup score from broader Premier and competitive history. It runs locally and leaves team history separate.

With auto_tune enabled (the default), each generation compares complete five-agent lineups in our wins and losses on this map. It uses current map ratings and your capability targets to measure how much of each target each past lineup covered, capped at 100%. Draws, future games, archived matches and incomplete lineups are excluded. This comparison works even when individual accounts are unlinked.

For each capability, the difference in mean coverage in percentage points is multiplied by n / (n + 4), where n is the smaller win or loss count. This gives a relative priority adjustment bounded to ±40%. For example, 80% versus 60% coverage with four wins and six losses increases that skill's priority by 10%. Without both wins and losses it stays unchanged. The solver reports sample counts and adjustments and leaves saved values, disabled priorities, role limits, locks, eligibility and minimums intact. Switching off auto_tune restores manual priorities. Linked player experience and pair records have separate weights.

These comparisons reflect correlations within this team's history. Opponent strength and patch changes can also affect outcomes.

## How to tune a map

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
| Familiarity | 5 | How often these exact linked players picked these respective agents on this map, capped at five games per pair |
| Pair outcomes | 20 | Average of ten pair scores from our completed, unarchived matches on this map |

Comfort uses a quadratic curve before averaging the five picks. MAIN scores 100, GOOD 56, AVERAGE 25, unrated 14, BAD 6 and NOT_PLAYED 0. With other factors equal, a main plus an average pick beats two good picks (125 vs 112), but a main plus a bad pick does not (106 vs 112). Eligibility, explicit locks and the strategy’s comfort weight still apply.

Historical pair scores distinguish who played each agent, even when a manual bonus allows swaps. Both players need linked accounts on the scoreboard. Each pair starts at 50 with four neutral games. Its score is 100 × (wins + half the draws + 2) / (games + 4), rounded down. One win yields 60. A pair with no matches stays at 50. Expand **Duos** on a result for the actual records and bonuses. Shared results reflect the entire lineup and opposition, so they cannot establish that a duo caused a win.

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
