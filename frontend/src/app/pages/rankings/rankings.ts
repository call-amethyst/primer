import { Component, computed, inject, signal } from '@angular/core';
import { Api } from '../../api';
import { Artwork } from '../../artwork';

interface Ranking { agent: string; rank: string }

@Component({
  selector: 'app-rankings',
  templateUrl: './rankings.html',
  styleUrl: './rankings.scss',
})
export class Rankings {
  private api = inject(Api);
  art = inject(Artwork);
  maps = signal<string[]>([]);
  agents = signal<string[]>([]);
  ranks = signal<string[]>([]);
  map = signal('');
  selected = signal('');
  values = signal<Record<string, string>>({});
  busy = signal(false);
  error = signal('');
  labels: Record<string, string> = {
    MAIN: 'Erste Wahl',
    GOOD: 'Gute Wahl',
    AVERAGE: 'Situativ',
    BAD: 'Nur im Notfall',
    NOT_PLAYED: 'Noch nie gespielt',
  };
  ordered = computed(() => {
    const priority = [...this.ranks(), ''];
    const score = (a: string) => priority.indexOf(this.values()[a] ?? '');
    return [...this.agents()].sort((a, b) => score(a) - score(b) || a.localeCompare(b));
  });

  constructor() {
    this.art.load('maps');
    this.art.load('agents');
    void this.load();
  }

  async load() {
    this.busy.set(true);
    this.error.set('');
    try {
      const [maps, agents, ranks] = await Promise.all([
        this.api.call<{maps: string[]}>('/maps'), this.api.call<{agents: string[]}>('/agents'),
        this.api.call<{ranks: string[]}>('/ranks'),
      ]);
      this.maps.set(maps.maps);
      this.agents.set(agents.agents);
      this.ranks.set(ranks.ranks);
      await this.choose(maps.maps[0]);
    } catch (e) {
      this.error.set((e as Error).message);
    } finally { this.busy.set(false); }
  }

  async choose(map: string) {
    this.busy.set(true);
    this.error.set('');
    try {
      const result = await this.api.call<{rankings: Ranking[]}>('/users/me/' + map + '/rankings');
      this.map.set(map);
      this.values.set(Object.fromEntries(result.rankings.map(r => [r.agent, r.rank])));
      this.selected.set('');
    } catch (e) {
      this.error.set((e as Error).message);
    } finally { this.busy.set(false); }
  }

  async rate(rank: string) {
    const agent = this.selected();
    this.busy.set(true);
    this.error.set('');
    try {
      const path = '/users/me/' + this.map() + '/rankings/' + encodeURIComponent(agent);
      if (rank) await this.api.command(path, 'PUT', { rank });
      else await this.api.command(path, 'DELETE');
      this.values.update(old => ({ ...old, [agent]: rank }));
    } catch (e) {
      this.error.set((e as Error).message);
    } finally { this.busy.set(false); }
  }
}
