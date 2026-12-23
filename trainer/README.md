# Training the lineup scorer

This tool runs locally. It reads completed Premier and competitive reports from HenrikDev into a separate SQLite cache. Imported training games never become Primer matches. The API can score lineups without Python or a provider key.

## Collect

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

The request budget includes discovery, detail downloads and retries. The default 6.8 seconds between starts allows up to nine requests per minute alongside one Primer worker, which is paced at one request per three seconds. If the trainer has the key to itself, wait one minute after other clients stop and use --exclusive for up to 29 per minute. Allow a minute before resuming the worker. Other services using the key are outside this limiter.

Discovery queues match IDs before downloading reports. An interrupted discovery pass can be rerun. Use a request budget larger than the discovery pass. After reaching the request cap, drain remaining IDs without repeating discovery.

```sh
python trainer/collect.py --resume --requests 1000
```

Timing and completed IDs persist across runs. HTTP 429 honors Retry-After or waits 61 seconds. Transient errors get up to five attempts. A failed request stays pending. HTTP 404, unsupported games and draws are marked excluded. Inconsistent reports are marked invalid. Review the counts before training. Provider history may be incomplete. A single Premier team may supply too few games. Do not expect a particular sample count.

The hidden .training directory contains the SQLite cache and report. It stores match UUID, time, map, queue, both compositions and winner. Player names, PUUIDs, raw reports and keys are omitted. Keep the cache private. Delete .training/games.sqlite with the collector stopped to reset the dataset.

## Fit and activate

```sh
python trainer/fit.py --queue both --publish
docker compose up -d --build api
```

If the API already runs with the updated Compose configuration, use `docker compose restart api` after publishing. For native Rust set PRIMER_COMPOSITION_MODEL to the absolute path to backend/.training/model.json. Each process loads the export once, on first use. Move the file away and restart to roll back. The two hidden directories are ignored by Git.

Omit --publish for evaluation only. The report in .training/report.json gives split sizes, candidate losses, the selected model and accepted maps. Try --queue premier when there is enough Premier history. The default pools both queues. Competitive results may transfer poorly to coordinated Premier games. Use --queue competitive for that queue alone. Keep a consistent policy across runs to avoid selecting on the test set.

**Teamcomp** shows the estimator when a supported map has a model and automatic tuning is enabled. Each supported lineup shows its signed adjustment. A missing, unsupported or invalid export leaves the ordinary solver in place. A failed training run leaves the previous export untouched. A successful publish replaces the entire previous export with just the passing maps.

## What the trainer learns

- A game is one observation with two five-agent sides. The target is which side won. Inputs are agent presence, map and agent-by-map interactions. Both sides use the same scoring function. Their score difference predicts the outcome. Swapping sides reverses that difference.
- The collector checks IDs, queue, timestamps, distinct players, complete lineups and round scores. It drops games where neither side won 13 rounds. Training skips maps and agents outside Primer's supported set.
- With at least 200 supported matches, chronological splits reserve approximately 70% for fitting, 15% for early stopping and model selection, and the newest 15% for testing. Equal timestamps stay together.
- The trainer fits regularized logistic regression and a neural network with 32 and 16 hidden units. It selects the lower validation log loss. The selected model must beat neutral predictions. Each map requires at least 60 training games and 20 supported test games. Each agent needs at least five training appearances there. The rounded model must improve map test log loss on 50/50 by at least 0.002. These are conservative defaults, not a significance test.
- Each lineup's strength is centered on historical training sides for its map, multiplied by six, rounded and clipped to ±5 points. The export precomputes this table so the solver never runs a neural network in the search loop. Unsupported lineups receive no adjustment. Team reviews, explicit locks, player-specific duos and historical team tuning still run separately. Ability minimums and role limits remain hard constraints.
- Composition alone cannot separate player skill, patch effects and opponent strength. The adjustment is a ranking signal. It is not a forecast of the team's win probability or evidence that a specific pick caused a win.

Run the offline test suite with `python -m unittest discover -s trainer -v`.
