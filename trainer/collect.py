"""Resumable HenrikDev collector. Only matchup features and results survive."""
import argparse
import datetime as dt
import email.utils
import http.client
import json
import os
from pathlib import Path
import re
import sqlite3
import time
from uuid import UUID

from dotenv import load_dotenv

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".training" / "games.sqlite"
PREMIER = {"premier", "premier-season", "premier-tournament", "premier-playoff"}
MAX_BYTES = 16 * 1024 * 1024


def database(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    db = sqlite3.connect(path)
    db.executescript("""
        CREATE TABLE IF NOT EXISTS pending(id TEXT PRIMARY KEY, status TEXT DEFAULT 'new');
        CREATE TABLE IF NOT EXISTS games(
          id TEXT PRIMARY KEY, started INTEGER, arena TEXT, queue TEXT,
          red TEXT, blue TEXT, won INTEGER);
        CREATE TABLE IF NOT EXISTS clock(id INTEGER PRIMARY KEY, ready REAL);
        INSERT OR IGNORE INTO clock VALUES(1,0);
    """)
    return db


def https(path, key):
    conn = http.client.HTTPSConnection("api.henrikdev.xyz", timeout=30)
    try:
        conn.request("GET", "/valorant/" + path,
                     headers={"Authorization": key, "User-Agent": "Primer-Offline/1"})
        response = conn.getresponse()
        # Never follow redirects with credentials.
        body = response.read(MAX_BYTES + 1)
        if len(body) > MAX_BYTES:
            raise ValueError("Oversized provider response")
        return response.status, response.getheader("Retry-After"), body
    finally:
        conn.close()


def cooldown(header, now):
    if header and header.isdigit():
        return max(1, int(header))
    if header:
        try:
            return max(1, email.utils.parsedate_to_datetime(header).timestamp() - now)
        except (ValueError, TypeError, OverflowError):
            pass
    return 61


class Client:
    def __init__(self, db, key, exclusive, limit, send=https, now=time.time, sleep=time.sleep):
        self.db, self.key, self.limit = db, key, limit
        self.send, self.now, self.sleep = send, now, sleep
        self.interval = 2.1 if exclusive else 6.8
        self.requests = 0

    def reserve(self):
        if self.requests >= self.limit:
            raise SystemExit("Request budget reached. Run again to resume.")
        while True:
            with self.db:
                self.db.execute("BEGIN IMMEDIATE")
                ready = self.db.execute("SELECT ready FROM clock WHERE id=1").fetchone()[0]
                now = self.now()
                if ready <= now:
                    self.db.execute("UPDATE clock SET ready=? WHERE id=1", (now + self.interval,))
                    self.requests += 1
                    return
            self.sleep(ready - now)

    def get(self, path):
        for attempt in range(5):
            self.reserve()
            try:
                status, retry, body = self.send(path, self.key)
            except (OSError, http.client.HTTPException):
                status, retry, body = 503, None, b""
            if status == 200:
                envelope = json.loads(body)
                status = envelope["status"]
                if status == 200:
                    return envelope["data"]
            if status == 404:
                return None
            if status != 429 and not 500 <= status < 600:
                raise SystemExit(f"Provider returned {status}. Check key, permissions and region.")
            delay = cooldown(retry, self.now()) if status == 429 or retry else 2 ** (attempt + 1)
            with self.db:
                self.db.execute("UPDATE clock SET ready=max(ready,?) WHERE id=1",
                                (self.now() + delay,))
        raise SystemExit("Provider unavailable after five attempts. Progress saved.")


def identifier(value):
    parsed = UUID(str(value))
    if not parsed.int:
        raise ValueError("Nil UUID")
    return str(parsed)


def discover(db, client, region, teams, players, pages):
    def enqueue(ids):
        with db:
            db.executemany("INSERT OR IGNORE INTO pending(id) VALUES(?)",
                           ((identifier(i),) for i in ids))

    for team in teams:
        history = client.get(f"v1/premier/{identifier(team)}/history")
        if history is None:
            raise SystemExit("Premier team history not found")
        enqueue(entry["id"] for entry in history["league_matches"])
        enqueue(match for event in history["tournament_matches"] for match in event["matches"])
    for player in players:
        seen = set()
        for page in range(1, pages + 1):
            rows = client.get(f"v1/by-puuid/stored-matches/{region}/{identifier(player)}"
                              f"?mode=competitive&size=20&page={page}")
            if not rows:
                if rows is None and page == 1:
                    raise SystemExit("Stored player history not found")
                break
            ids = set()
            for row in rows:
                meta = row.get("meta") or row.get("metadata") or row
                ids.add(identifier(meta.get("id") or meta.get("match_id") or meta.get("matchid")))
            if ids <= seen:
                break
            enqueue(ids)
            seen.update(ids)


def symbol(value):
    key = re.sub("[^A-Z0-9]", "", value.upper())
    if not 1 <= len(key) <= 40:
        raise ValueError("Invalid feature")
    return key


def matchup(game, expected):
    meta = game["metadata"]
    if identifier(meta["match_id"]) != expected:
        raise ValueError("Mismatched game")
    queue = meta["queue"]["id"].lower()
    if meta["is_completed"] is not True or queue not in PREMIER | {"competitive"}:
        return None
    start = dt.datetime.fromisoformat(meta["started_at"].replace("Z", "+00:00"))
    if start.tzinfo is None or start.timestamp() > time.time():
        raise ValueError("Invalid date")
    teams = {t["team_id"].lower(): t for t in game["teams"]}
    if set(teams) != {"red", "blue"} or len(game["teams"]) != 2:
        raise ValueError("Expected two sides")
    red, blue = teams["red"], teams["blue"]
    r, b = red["rounds"]["won"], blue["rounds"]["won"]
    if (r, b) != (blue["rounds"]["lost"], red["rounds"]["lost"]) or min(r, b) < 0:
        raise ValueError("Inconsistent scores")
    if r == b or max(r, b) < 13:
        return None
    if red["won"] is not (r > b) or blue["won"] is not (b > r):
        raise ValueError("Inconsistent winner")
    players = game["players"]
    if len(players) != 10 or len({identifier(p["puuid"]) for p in players}) != 10:
        raise ValueError("Incomplete roster")
    sides = []
    for side in ("red", "blue"):
        agents = sorted({symbol(p["agent"]["name"]) for p in players
                         if p["team_id"].lower() == side})
        if len(agents) != 5:
            raise ValueError("Incomplete composition")
        sides.append(",".join(agents))
    return (expected, int(start.timestamp()), symbol(meta["map"]["name"]),
            "premier" if queue in PREMIER else queue, *sides, int(r > b))


def drain(db, client, region):
    count = 0
    for (match_id,) in db.execute("SELECT id FROM pending WHERE status='new' ORDER BY rowid").fetchall():
        game = client.get(f"v4/match/{region}/{match_id}")
        try:
            row = matchup(game, match_id) if game is not None else None
            status = "ok" if row else "excluded"
        except (TypeError, KeyError, ValueError, AttributeError):
            row, status = None, "invalid"
        with db:
            if row:
                db.execute("INSERT OR IGNORE INTO games VALUES(?,?,?,?,?,?,?)", row)
            db.execute("UPDATE pending SET status=? WHERE id=?", (status, match_id))
        count += 1
        if count % 25 == 0:
            print(f"Processed {count} reports", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exclusive", action="store_true", help="Only when no other client uses the key")
    parser.add_argument("--pages", type=int, default=25)
    parser.add_argument("--requests", type=int, default=1000)
    parser.add_argument("--resume", action="store_true", help="Drain queued reports without rediscovery")
    parser.add_argument("--ids", type=Path, help="Local text file with one authorized match UUID per line")
    args = parser.parse_args()
    load_dotenv(ROOT / ".env", interpolate=False)
    key = os.getenv("HENRIK_API_KEY", "").strip()
    region = os.getenv("PRIMER_PREMIER_REGION") or "eu"
    if not key or region not in {"eu", "na", "ap", "kr", "latam", "br"}:
        parser.error("Set HENRIK_API_KEY and a supported PRIMER_PREMIER_REGION")
    if args.requests < 1 or args.pages < 1:
        parser.error("Expected positive budgets")
    db = database(CACHE)
    client = Client(db, key, args.exclusive, args.requests)
    teams = os.getenv("PRIMER_TRAIN_TEAMS") or os.getenv("PRIMER_PREMIER_TEAM_ID", "")
    players = os.getenv("PRIMER_TRAIN_PUUIDS", "")
    def split(s):
        return [v.strip() for v in s.split(",") if v.strip()]

    try:
        if not args.resume:
            if args.ids:
                with db:
                    db.executemany("INSERT OR IGNORE INTO pending(id) VALUES(?)",
                                   ((identifier(line.strip()),) for line in args.ids.read_text().splitlines() if line.strip()))
            if not (teams or players or args.ids):
                parser.error("Configure a team, consenting players or --ids")
            discover(db, client, region, split(teams), split(players), args.pages)
        drain(db, client, region)
    except (ValueError, KeyError, TypeError, AttributeError):
        raise SystemExit("Invalid UUID or unexpected provider response. Check configuration and schema.") from None
    finally:
        print("Requests", client.requests, "Cache",
              dict(db.execute("SELECT status,count(*) FROM pending GROUP BY status")))
        db.close()


if __name__ == "__main__":
    main()
