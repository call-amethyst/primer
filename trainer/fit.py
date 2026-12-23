"""Fit shared side-strength models, validate chronologically and freeze map scores."""
import argparse
from collections import Counter
import itertools
import json
import math
import os
from pathlib import Path
import sqlite3
import tempfile

os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")
import numpy as np

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".training" / "games.sqlite"
OUTPUT = ROOT / "backend" / ".training" / "model.json"
BASELINE = math.log(2)
MIN_TEST = 20
AGENTS = "ASTRA BREACH BRIMSTONE CHAMBER CLOVE CYPHER DEADLOCK FADE GEKKO HARBOR HUSH ISO JETT KAYO KILLJOY MIKS NEON OMEN PHOENIX RAZE REYNA SAGE SKYE SOVA TEJO VETO VIPER VYSE WAYLAY YORU".split()
MAPS = "BIND HAVEN SPLIT ASCENT ICEBOX BREEZE FRACTURE PEARL LOTUS SUNSET ABYSS CORRODE SUMMIT".split()


def read(db, queue):
    rows = []
    for started, arena, red, blue, won in db.execute(
            "SELECT started,arena,red,blue,won FROM games WHERE ?='both' OR queue=? ORDER BY started,id",
            (queue, queue)):
        a, b = red.split(","), blue.split(",")
        if (arena in MAPS and len(a) == len(b) == len(set(a)) == len(set(b)) == 5
                and set(a + b) <= set(AGENTS) and won in (0, 1)):
            rows.append((started, arena, a, b, won))
    return rows


def split(rows):
    if len(rows) < 200:
        raise ValueError(f"Only {len(rows)} supported games. Collect at least 200.")
    first, second = (rows[len(rows) * p // 100][0] for p in (70, 85))
    parts = [[r for r in rows if lo <= r[0] < hi]
             for lo, hi in [(0, first), (first, second), (second, math.inf)]]
    if len(parts[0]) < 100 or min(map(len, parts[1:])) < MIN_TEST:
        raise ValueError("Insufficient independent timestamps for chronological evaluation")
    return parts


class Features:
    """No identity, date, round score, KDA or post-match fields enter the model."""
    def __init__(self, rows):
        self.maps = sorted({row[1] for row in rows})
        self.index = {a: i for i, a in enumerate(AGENTS)}
        self.width = len(AGENTS) * (1 + len(self.maps)) + len(self.maps)

    def encode(self, maps, sides):
        x = np.zeros((len(sides), self.width), dtype=np.float32)
        ids = np.array([[self.index[a] for a in side] for side in sides])
        row = np.arange(len(sides))[:, None]
        x[row, ids] = 1
        for i, arena in enumerate(self.maps):
            hit = np.flatnonzero(np.asarray(maps) == arena)
            x[hit, len(AGENTS) + i] = 1
            base = len(AGENTS) * (i + 1) + len(self.maps)
            x[hit[:, None], base + ids[hit]] = 1
        return x

    def batch(self, rows):
        maps = [r[1] for r in rows]
        return (self.encode(maps, [r[2] for r in rows]),
                self.encode(maps, [r[3] for r in rows]),
                np.array([r[4] for r in rows], dtype=np.float32))


def forward(weights, x):
    # Shared tower. Subtracting the two outputs makes swapping sides negate the logit.
    layers = [x]
    for w in weights[:-1]:
        layers.append(np.tanh(layers[-1] @ w))
    layers.append(layers[-1] @ weights[-1])
    return layers


def log_loss(logits, y):
    return float(np.mean(np.logaddexp(0, logits) - y * logits))


def predict(weights, x):
    return forward(weights, x)[-1].ravel()


def train(kind, train_set, validation, epochs=60):
    rng = np.random.default_rng(42)
    a, b, y = train_set
    va, vb, vy = validation
    widths = [a.shape[1], *([32, 16] if kind == "mlp" else []), 1]
    weights = [(rng.standard_normal((m, n)) * math.sqrt(2 / (m + n))).astype(np.float32)
               for m, n in zip(widths, widths[1:])]
    if kind == "logistic":
        weights[0].fill(0)
    moments = [np.zeros_like(w) for w in weights]
    scales = [np.zeros_like(w) for w in weights]
    best, snapshot, stale, step = math.inf, None, 0, 0
    for _ in range(epochs):
        order = rng.permutation(len(y))
        for start in range(0, len(y), 128):
            idx = order[start:start+128]
            layers = forward(weights, np.vstack((a[idx], b[idx])))
            left, right = np.split(layers[-1], 2)
            probability = 1 / (1 + np.exp(np.clip(right - left, -40, 40)))
            delta = (probability - y[idx, None]) / len(idx)
            grad = np.vstack((delta, -delta))
            step += 1
            for i in reversed(range(len(weights))):
                w = weights[i]
                dw = layers[i].T @ grad + 0.003 * w
                if i:
                    grad = (grad @ w.T) * (1 - layers[i] ** 2)
                moments[i] = 0.9 * moments[i] + 0.1 * dw
                scales[i] = 0.999 * scales[i] + 0.001 * dw**2
                w -= 0.008 * (moments[i] / (1 - 0.9**step)) / (
                    np.sqrt(scales[i] / (1 - 0.999**step)) + 1e-8)
        loss = log_loss(predict(weights, va) - predict(weights, vb), vy)
        if loss < best - 1e-6:
            snapshot, best, stale = [w.copy() for w in weights], loss, 0
        else:
            stale += 1
            if stale >= 7:
                break
    if snapshot is None:
        raise ValueError("Training diverged")
    return best, snapshot


def freeze(features, weights, arena, agents, center):
    # The Rust lookup uses sum(C(index, position + 1)) for sorted indices.
    combos = itertools.combinations(range(len(agents)), 5)
    scores = np.zeros(math.comb(len(agents), 5), dtype=np.int8)
    while batch := list(itertools.islice(combos, 2048)):
        index = [sum(math.comb(j, k) for k, j in enumerate(combo, 1)) for combo in batch]
        sides = [[agents[j] for j in choice] for choice in batch]
        x = features.encode([arena] * len(sides), sides)
        scores[index] = points(predict(weights, x), center)
    return scores.tolist()


def points(strength, center):
    return np.clip(np.rint((strength - center) * 6), -5, 5)


def fit(rows):
    training, validation, test = split(rows)
    features = Features(training)
    data = features.batch(training)
    valid = features.batch(validation)
    candidates = {kind: train(kind, data, valid) for kind in ("logistic", "mlp")}
    chosen = min(candidates, key=lambda k: candidates[k][0])
    val_loss, weights = candidates[chosen]
    report = {"games": list(map(len, (training, validation, test))), "neutral": BASELINE,
              "validation": {k: v[0] for k, v in candidates.items()}, "selected": chosen,
              "maps": {}}
    export = {"version": 1, "estimator": chosen, "maps": {}}
    # Evaluate the quantized scores that will actually ship, once, on newer games.
    for arena in features.maps:
        prior = [r for r in training if r[1] == arena]
        counts = Counter(a for r in prior for a in r[2] + r[3])
        agents = sorted(a for a, count in counts.items() if count >= 5)
        held = [r for r in test if r[1] == arena and set(r[2] + r[3]) <= set(agents)]
        info = report["maps"][arena] = {"train": len(prior), "held_out": len(held), "approved": False}
        if len(held) < MIN_TEST or len(prior) < 60 or len(agents) < 6:
            continue
        a, b, _ = features.batch(prior)
        center = float(predict(weights, np.vstack((a, b))).mean())
        a, b, y = features.batch(held)
        logits = (points(predict(weights, a), center) - points(predict(weights, b), center)) / 6
        loss = info["test_loss"] = log_loss(logits, y)
        if val_loss >= BASELINE or loss >= BASELINE - 0.002:
            continue
        info["approved"] = True
        export["maps"][arena] = {"agents": agents, "held_out": len(held),
                                 "offsets": freeze(features, weights, arena, agents, center)}
    return report, export


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as temp:
        json.dump(data, temp, allow_nan=False, separators=(",", ":"))
    os.replace(temp.name, path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--queue", choices=("both", "premier", "competitive"), default="both")
    parser.add_argument("--publish", action="store_true", help="Replace the local model on a passing run")
    args = parser.parse_args()
    if not CACHE.is_file():
        parser.error("Collect history first")
    with sqlite3.connect(CACHE) as db:
        rows = read(db, args.queue)
    try:
        report, model = fit(rows)
    except ValueError as exc:
        parser.error(str(exc))
    report["queue"] = args.queue
    print(json.dumps(report, indent=2))
    write(CACHE.parent / "report.json", report)
    if not model["maps"]:
        raise SystemExit("No map passed. Existing model left untouched.")
    if args.publish:
        write(OUTPUT, model)
        print("Published locally. Restart the API to load the model.")


if __name__ == "__main__":
    main()
