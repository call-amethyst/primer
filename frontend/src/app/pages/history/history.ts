import { Component, DestroyRef, inject, signal } from '@angular/core';
import { DatePipe, DecimalPipe } from '@angular/common';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';
import { Api, ApiError } from '../../api';

interface Source {
  user_id: string;
  linked: boolean;
  active: boolean;
  games: number;
  pending: number;
  oldest_played_at?: string | null;
  archive_page?: number | null;
  last_poll: string | null;
  problem: string | null;
}
interface Status {
  configured: boolean;
  premier: number;
  competitive: number;
  rounds: number;
  pending: number;
  retrying: number;
  problem: string | null;
  sources: Source[];
  profiles: {user_id: string; agent: string; games: number; won: number; rounds: number}[];
}

@Component({
  selector: 'app-history',
  imports: [DatePipe, DecimalPipe, FormsModule, RouterLink],
  templateUrl: './history.html',
  styleUrl: './history.scss',
})
export class HistoryPage {
  readonly api = inject(Api);
  readonly data = signal<Status | null>(null);
  readonly error = signal('');
  readonly notice = signal('');
  readonly busy = signal(false);
  selected = '';
  riot = '';
  consent = false;
  filter = '';
  private revision = 0;
  private members: {id:string; riot_name:string}[] = [];

  constructor() {
    void this.load();
    if (this.api.team()?.admin) {
      void this.api.call<{id:string; riot_name:string}[]>('/users')
        .then(rows => { this.members = rows; })
        .catch(() => { /* Manual Riot ID entry still works. */ });
    }
    const timer = setInterval(() => {
      if (!document.hidden && !this.busy()) void this.load();
    }, 15000);
    inject(DestroyRef).onDestroy(() => clearInterval(timer));
  }

  async load() {
    const id = ++this.revision;
    try {
      const status = await this.api.call<Status>('/history');
      if (id === this.revision) {
        this.data.set(status);
        if (!this.selected && !this.busy()) this.error.set('');
      }
    } catch (e) {
      if (id === this.revision) this.error.set((e as Error).message);
    }
  }

  select(id = '') {
    this.selected = id;
    this.riot = id ? this.members.find(m => m.id === id)?.riot_name ?? '' : '';
    this.consent = false;
    this.error.set('');
    this.notice.set('');
  }

  async change(action: 'start' | 'stop' | 'refresh', source?: Source) {
    if (this.busy()) return;
    if (action === 'start' && (!source || !this.consent || this.selected !== source.user_id)) return;
    if (action === 'stop' && !confirm('Import beenden und persönliche Ranked-Daten entfernen? Die Premier-Verknüpfung bleibt bestehen.')) return;
    this.busy.set(true);
    this.error.set('');
    this.notice.set('');
    try {
      if (action === 'refresh') await this.api.command('/history/sync', 'PUT');
      else if (source) {
        const path = '/history/players/' + source.user_id;
        if (action === 'start') {
          await this.api.command(path, 'PUT', {confirmed: true, riot_id: source.linked ? null : this.riot.trim()});
        } else await this.api.command(path, 'DELETE');
      }
      this.select();
      this.notice.set(action === 'stop' ? 'Import beendet.' : 'Import eingeplant. Die Anzeige aktualisiert sich alle 15 Sekunden.');
      await this.load();
    } catch (e) {
      this.error.set(e instanceof ApiError && e.status === 404 ? 'Riot ID nicht gefunden. Prüfe Name und Tag.' : (e as Error).message);
    } finally { this.busy.set(false); }
  }
}
