import { Injectable } from '@angular/core';

export interface Act {
  season: string;
  name: string;
  start: number;
  end: number;
}

// UTC boundaries from https://valorant-api.com/v1/seasons, for offline use.
// Each row ends with the exclusive end of the last Act.
const boundaries = {
  E1: ['2020-06-01T07:00:00Z', '2020-08-04', '2020-10-13', '2021-01-12'],
  E2: ['2021-01-12', '2021-03-02', '2021-04-27', '2021-06-22'],
  E3: ['2021-06-22', '2021-09-08', '2021-11-02', '2022-01-11'],
  E4: ['2022-01-11', '2022-03-01', '2022-04-26', '2022-06-21'],
  E5: ['2022-06-21', '2022-08-23', '2022-10-18', '2023-01-10'],
  E6: ['2023-01-10', '2023-03-07', '2023-04-25', '2023-06-27'],
  E7: ['2023-06-27', '2023-08-29', '2023-10-31', '2024-01-09'],
  E8: ['2024-01-09', '2024-03-05', '2024-04-30', '2024-06-26'],
  E9: ['2024-06-26', '2024-08-28', '2024-10-23', '2025-01-08'],
  V25: ['2025-01-08', '2025-03-05', '2025-04-30', '2025-06-25', '2025-08-20', '2025-10-15', '2026-01-07'],
  V26: ['2026-01-07', '2026-03-18', '2026-04-29', '2026-06-24', '2026-08-19', '2026-10-14', '2027-01-06'],
  V27: ['2027-01-06', '2027-03-17', '2027-04-28', '2027-06-23', '2027-08-18', '2027-10-13', '2028-01-05'],
};

export const fallbackActs: Act[] = Object.entries(boundaries).flatMap(([season, dates]) =>
  dates.slice(1).map((end, i) => ({
    season, name: ['I', 'II', 'III', 'IV', 'V', 'VI'][i],
    start: Date.parse(dates[i]), end: Date.parse(end),
  })),
);

interface SeasonRecord {
  uuid: string;
  parentUuid: string | null;
  type: string | null;
  displayName: string;
  startTime: string;
  endTime: string;
}

export function parseActs(records: SeasonRecord[]): Act[] {
  const names = new Map(records.map(row => [row.uuid, row.displayName]));
  return records.flatMap(row => {
    if (row.type !== 'EAresSeasonType::Act' || !row.parentUuid) return [];
    // A season can span two different parent UUIDs that share a display name.
    const season = names.get(row.parentUuid)?.replace(/^EPISODE /i, 'E');
    const name = row.displayName.replace(/^ACT /i, '');
    const start = Date.parse(row.startTime);
    const end = Date.parse(row.endTime);
    return season && name && start < end ? [{season, name, start, end}] : [];
  });
}

@Injectable({ providedIn: 'root' })
export class SeasonCalendar {
  async load(): Promise<Act[]> {
    try {
      const response = await fetch('https://valorant-api.com/v1/seasons', {
        credentials: 'omit', referrerPolicy: 'no-referrer', signal: AbortSignal.timeout(2000),
      });
      if (!response.ok) return fallbackActs;
      const acts = parseActs((await response.json()).data);
      if (acts.length) return acts;
    } catch {
      // The public calendar must never block access to the team's history.
    }
    return fallbackActs;
  }
}

export function seasonIndex<T extends { played_at: string }>(games: T[], acts: Act[], now: number) {
  const periods = new Map<string, T[]>([['all', games]]);
  const groups = new Map<string, Act[]>();
  const ordered = [...acts].sort((a, b) => b.start - a.start);
  const at = (time: number) => ordered.find(a => a.start <= time && time < a.end);
  const add = (key: string, game: T) => {
    const rows = periods.get(key);
    if (rows) rows.push(game);
    else periods.set(key, [game]);
  };
  for (const game of games) {
    const act = at(Date.parse(game.played_at));
    if (act) {
      add(act.season, game);
      add(actKey(act), game);
    } else {
      add('other', game);
    }
  }
  for (const act of ordered) {
    if (!periods.has(actKey(act))) continue;
    const group = groups.get(act.season);
    if (group) group.push(act);
    else groups.set(act.season, [act]);
  }
  const current = at(now);
  const populated = ordered.filter(act => periods.has(actKey(act)));
  const preferred = populated.find(act => act.start <= now) ?? populated.at(-1);
  return { periods, groups: Array.from(groups, ([season, items]) => ({season, items})),
    current, initial: preferred ? actKey(preferred) : 'all' };
}

export function actKey(act: Act) {
  return act.season + ':' + act.name;
}
