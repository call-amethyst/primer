import { Component, computed, effect, inject, signal } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { Api, ApiError } from '../../api';
import { Artwork } from '../../artwork';

type Status = 'available' | 'unknown' | 'unavailable';
type Answer = Status | null;
type Kind = 'practice' | 'scrim' | 'normal' | 'playoff' | 'other';

interface EventSlot {
  id: string;
  starts_at: string;
  ends_at: string | null;
  kind: Kind;
  custom_type: string | null;
  map: string | null;
  opponent: string | null;
  premier: boolean;
  my_status: Answer;
}

interface Member {
  user_id: string;
  name: string;
  status: Answer;
}

const kinds: Record<Kind, string> = {
  practice: 'Training', scrim: 'Scrim', normal: 'Match', playoff: 'Playoff', other: 'Sonstiges',
};

const day = new Intl.DateTimeFormat('de-DE', { weekday: 'short', day: 'numeric', month: 'short' });
const clock = new Intl.DateTimeFormat('de-DE', { hour: '2-digit', minute: '2-digit' });

@Component({
  selector: 'app-schedule',
  imports: [RouterLink],
  templateUrl: './schedule.html',
  styleUrl: './schedule.scss',
})
export class Schedule {
  readonly api = inject(Api);
  readonly art = inject(Artwork);
  readonly timezone = clock.resolvedOptions().timeZone;
  readonly options: Status[] = ['available', 'unknown', 'unavailable'];
  readonly labels: Record<Status, string> = {
    available: 'Dabei', unknown: 'Noch unsicher', unavailable: 'Kann nicht',
  };
  readonly events = signal<EventSlot[]>([]);
  readonly selected = signal<string | null>(null);
  readonly current = computed(() => this.events().find(e => e.id === this.selected()));
  readonly members = signal<Member[]>([]);
  readonly groups = computed(() => [...this.options, null].map(status => ({
    status, people: this.members().filter(m => m.status === status),
  })));
  readonly busy = signal(false);
  readonly loadingTeam = signal(false);
  readonly error = signal('');
  readonly teamError = signal('');
  readonly feedback = signal('');
  private request = 0;

  constructor() {
    this.art.load('maps');
    const event = inject(ActivatedRoute).snapshot.queryParamMap.get('event');
    void this.refresh(event);
    // Expire the first slot even when the page stays open across queue start.
    effect(cleanup => {
      const first = this.events()[0];
      if (!first) return;
      const delay = Math.min(2147483647, Math.max(0, Date.parse(first.starts_at) - Date.now() + 1));
      const timer = setTimeout(() => this.expire(), delay);
      cleanup(() => clearTimeout(timer));
    });
  }

  title(slot: EventSlot) {
    const kind = slot.custom_type || kinds[slot.kind];
    return slot.premier ? 'Premier · ' + kind : slot.opponent ? kind + ' gegen ' + slot.opponent : kind + ' · Gegner offen';
  }

  date(iso: string) { return day.format(new Date(iso)); }

  time(slot: EventSlot) {
    const start = new Date(slot.starts_at);
    if (!slot.ends_at) return clock.format(start);
    const end = new Date(slot.ends_at);
    const nextDay = start.toDateString() === end.toDateString() ? '' : day.format(end) + ' ';
    return clock.format(start) + ' – ' + nextDay + clock.format(end);
  }

  async refresh(preferred = this.selected()) {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    this.feedback.set('');
    try {
      const rows = await this.api.list<EventSlot>('/schedule');
      this.events.set(rows.filter(row => Date.parse(row.starts_at) > Date.now()));
      const match = this.events().find(e => e.id === preferred);
      if (preferred && !match) this.feedback.set('Dieser Termin ist nicht mehr verfügbar.');
      void this.select(match ?? this.events()[0]);
    } catch (e) {
      this.error.set((e as Error).message);
    } finally {
      this.busy.set(false);
    }
  }

  private expire(id?: string) {
    this.events.update(rows => rows.filter(e => e.id !== id && Date.parse(e.starts_at) > Date.now()));
    if (!this.current()) {
      this.feedback.set('Dieser Termin ist nicht mehr verfügbar.');
      void this.select(this.events()[0]);
    }
  }

  choose(slot: EventSlot) {
    this.feedback.set('');
    this.error.set('');
    return this.select(slot);
  }

  async select(slot?: EventSlot) {
    const request = ++this.request;
    this.selected.set(slot?.id ?? null);
    this.members.set([]);
    this.teamError.set('');
    this.loadingTeam.set(!!slot);
    if (!slot) return;
    try {
      const rows = await this.api.call<Member[]>('/schedule/' + slot.id + '/attendance');
      if (request !== this.request) return;
      this.members.set(rows);
      const mine = rows.find(m => m.user_id === this.api.team()?.id);
      if (mine && mine.status !== slot.my_status) this.update(slot.id, mine.status);
    } catch (e) {
      if (request !== this.request) return;
      if (e instanceof ApiError && e.status === 404) this.expire(slot.id);
      else this.teamError.set((e as Error).message);
    } finally {
      if (request === this.request) this.loadingTeam.set(false);
    }
  }

  private update(id: string, status: Answer) {
    this.events.update(rows => rows.map(e => e.id === id ? { ...e, my_status: status } : e));
    if (this.selected() === id) {
      this.members.update(rows => rows.map(m => m.user_id === this.api.team()?.id ? { ...m, status } : m));
    }
  }

  async answer(status: Answer) {
    const slot = this.current();
    if (!slot || this.busy() || this.loadingTeam() || status === slot.my_status) return;
    if (Date.parse(slot.starts_at) <= Date.now()) return this.expire(slot.id);
    this.busy.set(true);
    this.error.set('');
    this.feedback.set('');
    const path = '/schedule/' + slot.id + '/attendance';
    try {
      if (status === null) await this.api.command(path, 'DELETE');
      else await this.api.command(path, 'PUT', { status });
      this.update(slot.id, status);
      if (this.selected() === slot.id) this.feedback.set(status ? 'Antwort gespeichert.' : 'Antwort zurückgesetzt.');
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) this.expire(slot.id);
      else this.error.set((e as Error).message);
    } finally {
      this.busy.set(false);
    }
  }
}
