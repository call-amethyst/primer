import json
from pathlib import Path
import tempfile
import unittest
from uuid import UUID

import collect
import fit
import numpy as np


def uid(n):
    return str(UUID(int=n))


def fixture():
    return {
        "metadata": {"match_id": uid(10), "queue": {"id": "competitive"},
                     "started_at": "2025-01-01T10:00:00Z", "is_completed": True,
                     "map": {"name": "Bind"}},
        "teams": [{"team_id": color, "won": r > b, "rounds": {"won": r, "lost": b}}
                  for color, r, b in [("Red", 13, 9), ("Blue", 9, 13)]],
        "players": [{"puuid": uid(i + 100), "name": "private", "agent": {"name": agent},
                     "team_id": "Red" if i < 5 else "Blue"}
                    for i, agent in enumerate(fit.AGENTS[:10])]
    }


class Collection(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.db = collect.database(Path(tmp.name) / "cache")
        self.addCleanup(self.db.close)
        self.t = 0

    def sleep(self, seconds):
        self.t += seconds

    def client(self, send, limit=100, exclusive=False):
        return collect.Client(self.db, "test", exclusive, limit, send, lambda: self.t, self.sleep)

    def test_limit_retries_and_resume(self):
        starts = []

        def send(path, key):
            starts.append(self.t)
            if len(starts) == 1:
                return 429, "73", b""
            return 200, None, b'{"status":200,"data":[]}'

        for exclusive, maximum in [(False, 9), (True, 29)]:
            starts.clear()
            for _ in range(2):
                client = self.client(send, 35, exclusive)
                with self.assertRaises(SystemExit):
                    for _ in range(36):
                        client.get("fixture")
            self.assertGreaterEqual(starts[1] - starts[0], 73)
            for start in starts:
                self.assertLessEqual(sum(start <= t < start + 60 for t in starts), maximum)

    def test_dedup_privacy_and_paging(self):
        calls = []

        def send(path, key):
            calls.append(path)
            if "history" in path:
                data = {"league_matches": [{"id": uid(10)}],
                        "tournament_matches": [{"matches": [uid(10)]}]}
            elif "stored-matches" in path:
                data = [{"meta": {"id": uid(10)}}]
            else:
                data = fixture()
            return 200, None, json.dumps({"status": 200, "data": data}).encode()

        client = self.client(send)
        collect.discover(self.db, client, "eu", [uid(1)], [uid(2)], 20)
        collect.drain(self.db, client, "eu")
        collect.drain(self.db, client, "eu")
        self.assertEqual(len(calls), 4)
        self.assertIn("page=2", calls[2])
        row, = self.db.execute("SELECT * FROM games")
        self.assertEqual(row[-1], 1)
        self.assertNotIn("private", str(row))
        self.assertNotIn(uid(100), str(row))

    def test_filter_and_identity(self):
        game = fixture()
        with self.assertRaises(ValueError):
            collect.matchup(game, uid(11))
        for mode in ("premier", "premier-tournament"):
            game["metadata"]["queue"]["id"] = mode
            self.assertEqual(collect.matchup(game, uid(10))[3], "premier")
        game["metadata"]["queue"]["id"] = "deathmatch"
        self.assertIsNone(collect.matchup(game, uid(10)))
        game["metadata"]["queue"]["id"] = "competitive"
        game["players"].pop()
        with self.assertRaises(ValueError):
            collect.matchup(game, uid(10))


class Training(unittest.TestCase):
    @staticmethod
    def rows():
        rng = np.random.default_rng(42)
        rows = []
        for i in range(500):
            a, b = [rng.choice(fit.AGENTS[:10], size=5, replace=False).tolist() for _ in range(2)]
            won = int(("ASTRA" in a) > ("ASTRA" in b))
            if ("ASTRA" in a) == ("ASTRA" in b):
                won = int(rng.integers(2))
            rows.append((i, "BIND", a, b, won))
        return rows

    def test_colex_export_matches_solver(self):
        agents = fit.AGENTS[:6]
        features = fit.Features(self.rows())
        weights = np.zeros((features.width, 1), dtype=np.float32)
        weights[:6, 0] = np.arange(6) / 6
        scores = fit.freeze(features, [weights], "BIND", agents, 2)
        self.assertEqual(scores, [-2, -1, 0, 1, 2, 3])

    def test_training_and_gate(self):
        rows = self.rows()
        report, model = fit.fit(rows)
        self.assertEqual(report["games"], [350, 75, 75])
        self.assertEqual(set(report["validation"]), {"logistic", "mlp"})
        offsets = model["maps"]["BIND"]["offsets"]
        self.assertEqual(len(offsets), 252)
        self.assertTrue(all(-5 <= v <= 5 for v in offsets))
        self.assertGreater(offsets[0], offsets[-1])
        self.assertEqual(model["version"], 1)
        self.assertEqual(model["maps"]["BIND"]["held_out"], 75)
        opposite = rows[:425] + [(t, m, a, b, 1-y) for t, m, a, b, y in rows[425:]]
        self.assertFalse(fit.fit(opposite)[1]["maps"])
        with self.assertRaises(ValueError):
            fit.fit(rows[:10])

    def test_no_outcome_leakage_and_side_swap(self):
        rows = self.rows()
        features = fit.Features(rows)
        a, b, y = features.batch(rows)
        for kind in ("logistic", "mlp"):
            _, w = fit.train(kind, (a, b, y), (a, b, 1-y), epochs=2)
            x, z = fit.predict(w, a), fit.predict(w, b)
            self.assertAlmostEqual(fit.log_loss(x-z, y), fit.log_loss(z-x, 1-y), places=5)
        inverted = [(t, m, r[::-1], l, 1-v) for t, m, l, r, v in rows]
        c, d, _ = features.batch(inverted)
        np.testing.assert_array_equal(a, d)
        np.testing.assert_array_equal(b, c)


if __name__ == "__main__":
    unittest.main()
