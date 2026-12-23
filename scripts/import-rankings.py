"""Validate the local Spieltage workbook or emit an atomic psql import on stdout."""

import argparse
import json
import re
import sys
from pathlib import Path
from uuid import UUID

from openpyxl import load_workbook

TIERS = {"very good": "MAIN", "good": "GOOD", "avarage": "AVERAGE",
         "average": "AVERAGE", "bad": "BAD", "not played": "NOTPLAYED"}
ALIASES = {"HABOR": "HARBOR", "PHEONIX": "PHOENIX"}


def agent_name(value):
    name = str(value).strip().upper().replace("/", "")
    if not re.fullmatch("[A-Z]+", name):
        raise ValueError(f"Invalid agent name: {value!r}")
    return ALIASES.get(name, name)


def read_pools(path):
    workbook = load_workbook(path, read_only=True, data_only=True)
    try:
        rows = list(workbook["Datenquelle"].iter_rows(max_row=152, max_col=47, values_only=True))
    finally:
        workbook.close()
    agents = {agent_name(row[16]) for row in rows[2:35] if row[16]}
    if len(agents) != 30:
        raise ValueError("Unexpected agent matrix in Q3:Q35")
    pools = {}
    for column in range(40, 47):
        name = str(rows[1][column] or "").strip()
        ranks = {}
        for start in range(2, 152, 30):
            tier = TIERS[str(rows[start][39]).strip().lower()]
            for row in rows[start:start + 30]:
                if not row[column]:
                    continue
                agent = agent_name(row[column])
                if agent not in agents or agent in ranks:
                    raise ValueError(f"Invalid or duplicate pick for {name}: {agent}")
                ranks[agent] = tier
        if not ranks:
            continue
        if not name or name in pools or ranks.keys() != agents:
            raise ValueError(f"Incomplete or ambiguous player column: {name}")
        pools[name] = ranks
    if not pools:
        raise ValueError("No complete player rankings found")
    return pools


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("workbook", type=Path)
    parser.add_argument("--mapping", type=Path, help="Local JSON object mapping sheet names to verified Primer user UUIDs")
    args = parser.parse_args()
    pools = read_pools(args.workbook)
    print(f"Validated {len(pools)} pools, {sum(map(len, pools.values()))} rankings.", file=sys.stderr)
    if not args.mapping:
        return
    mapping = json.loads(args.mapping.read_text(encoding="utf-8"))
    if not isinstance(mapping, dict) or mapping.keys() != pools.keys():
        parser.error("Provide one UUID per populated player column and no other keys.")
    users = {name: UUID(value) for name, value in mapping.items()}
    if len(set(users.values())) != len(users) or any(not uid.int for uid in users.values()):
        parser.error("Each player needs a unique non-nil UUID.")
    # Only parsed UUIDs, alphabetic agent IDs and constant ranks reach SQL.
    values = [f"('{users[name]}','{agent}','{rank}')" for name, ranks in pools.items()
              for agent, rank in ranks.items()]
    print("BEGIN;")
    print("INSERT INTO global_rankings(user_id,agent,rank) VALUES")
    print(",\n".join(values))
    print("ON CONFLICT(user_id,agent) DO NOTHING;")
    print("COMMIT;")


if __name__ == "__main__":
    main()
