import { DatePipe } from '@angular/common';
import { afterNextRender, Component, computed, ElementRef, Injector, inject, signal } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { FormsModule } from '@angular/forms';
import { Api } from '../../api';
import { Act, actKey, SeasonCalendar, seasonIndex } from './seasons';
import { Artwork } from '../../artwork';

interface Draft {
  opponent: string | null;
  played_at: string;
  map: string;
  kind: string;
  custom_type: string | null;
  participants: string[];
}
interface Score {
  ours: boolean;
  user_id: string | null;
  agent: string;
  kills: number;
  deaths: number;
  assists: number;
  score: number;
  damage: number;
}
interface Game extends Draft {
  id: string;
  archived: boolean;
  rounds_for: number | null;
  rounds_against: number | null;
  duration_ms: number | null;
  scoreboard: Score[];
}
interface Round {
  number: number;
  won: boolean;
  outcome: string;
  site: string | null;
  red_ours: boolean;
  events: {ms: number; red: boolean; killer: string; victim: string; weapon: string | null}[];
}
interface Comment { round_number: number | null; id: string; user_id: string; content: string; created_at: string }

@Component({
  selector: 'app-matches',
  imports: [FormsModule, DatePipe, RouterLink],
  templateUrl: './matches.html',
  styleUrl: './matches.scss',
})
export class Matches {
  api = inject(Api);
  private host = inject(ElementRef);
  private injector = inject(Injector);

  private showDetails() {
    afterNextRender(() => {
      const panel = this.host.nativeElement.querySelector('.details');
      panel?.focus({ preventScroll: true });
      panel?.scrollIntoView({ block: 'start' });
    }, { injector: this.injector });
  }

  focusEditor() { this.host.nativeElement.querySelector('textarea')?.focus(); }
  art = inject(Artwork);
  kinds: Record<string, string> = { scrim: 'Scrim', normal: 'Match', playoff: 'Playoff', other: 'Sonstiges' };
  choices = Object.keys(this.kinds);
  readonly sides = [true, false];

  upcoming(g: Game) {
    return !g.archived && g.rounds_for == null && Date.parse(g.played_at) > Date.now();
  }

  result(g: Game) {
    if (g.rounds_for == null || g.rounds_against == null) return '';
    if (g.rounds_for === g.rounds_against) return 'Unentschieden';
    return g.rounds_for > g.rounds_against ? 'Sieg' : 'Niederlage';
  }

  average(total: number, game: Game) {
    const rounds = (game.rounds_for ?? 0) + (game.rounds_against ?? 0);
    return rounds ? Math.round(total / rounds) : '–';
  }

  private readonly calendar = inject(SeasonCalendar);
  private acts: Act[] = [];
  readonly actKey = actKey;
  readonly period = signal('all');
  readonly history = signal(seasonIndex<Game>([], [], Date.now()));
  readonly games = computed(() => this.history().periods.get(this.period()) ?? []);
  readonly total = computed(() => this.history().periods.get('all')?.length ?? 0);

  async changePeriod(select: HTMLSelectElement) {
    const key = select.value;
    select.value = this.period();
    const rows = this.history().periods.get(key);
    if (!rows?.length || this.busy() || key === this.period()) return;
    if (!rows.some(g => g.id === this.current()?.id)) {
      if ((this.draft() || this.content.trim()) && !confirm('Entwurf verwerfen?')) return;
      await this.run(() => this.select(rows[0].id));
      if (this.error()) return;
    }
    this.period.set(key);
    this.host.nativeElement.querySelector('.games')?.scrollTo?.(0, 0);
  }

  maps = signal<string[]>([]);
  current = signal<Game | null>(null);
  comments = signal<Comment[]>([]);
  rounds = signal<Round[]>([]);
  round = signal<Round | null>(null);
  visible = computed(() => {
    const current = this.round();
    return current ? this.comments().filter(c => c.round_number === current.number) : this.comments();
  });
  draft = signal<Draft | null>(null);
  busy = signal(false);
  error = signal('');
  editing = '';
  lookup = '';
  content = '';
  commentId = '';

  constructor() {
    this.art.load('maps');
    const params = inject(ActivatedRoute).snapshot.queryParamMap;
    void this.run(async () => {
      await this.reload(params.get('match') ?? undefined);
      if (params.get('new') === 'scrim' && this.api.team()?.manage_matches) {
        this.edit(undefined, new Date(Date.now() + 3600000));
      }
    });
  }

  async run(task: () => Promise<void>) {
    if (this.busy()) return;
    this.error.set('');
    this.busy.set(true);
    try {
      await task();
    } catch (e) {
      this.error.set((e as Error).message);
    } finally { this.busy.set(false); }
  }

  private async reload(id?: string) {
    if (!this.maps().length) this.maps.set((await this.api.call<{maps: string[]}>('/maps')).maps);
    const [games, acts] = await Promise.all([
      this.api.list<Game>('/matches'), this.acts.length ? this.acts : this.calendar.load(),
    ]);
    this.acts = acts;
    const history = seasonIndex(games, acts, Date.now());
    const key = this.period();
    const initial = !this.total() || !history.periods.has(key) ? history.initial : key;
    this.history.set(history);
    this.period.set(initial);
    const next = id || this.games()[0]?.id;
    if (next) await this.select(next);
    else {
      this.current.set(null);
      this.comments.set([]);
      this.draft.set(null);
      this.compose();
    }
  }

  private async select(id: string) {
    if (!/^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(id)) throw new Error('Ungültige Match-ID.');
    const game = await this.api.call<Game>('/matches/' + id);
    const thread = await this.api.list<Comment>('/matches/' + id + '/comments');
    // A deep link, a new match or a date edit can cross an Act boundary.
    if (!game.archived && !this.games().some(row => row.id === game.id)) {
      const time = Date.parse(game.played_at);
      const act = this.acts.find(a => a.start <= time && time < a.end);
      this.period.set(act ? actKey(act) : 'other');
    }
    const rounds = game.rounds_for == null ? [] : await this.api.call<Round[]>('/matches/' + id + '/rounds');
    const before = this.current()?.id === game.id ? this.round()?.number : null;
    this.rounds.set(rounds);
    this.round.set(rounds.find(r => r.number === before) ?? null);
    this.current.set(game);
    this.comments.set(thread);
    this.draft.set(null);
    this.compose();
  }

  open(id: string) {
    if ((this.draft() || this.content.trim()) && !confirm('Entwurf verwerfen?')) return;
    return this.run(async () => {
      await this.select(id.trim());
      this.showDetails();
    });
  }

  refresh() {
    if ((this.draft() || this.content.trim()) && !confirm('Entwurf verwerfen?')) return;
    return this.run(() => this.reload(this.current()?.id));
  }

  edit(game?: Game, defaultTime = new Date()) {
    if (this.content.trim() && !confirm('Kommentar verwerfen?')) return;
    this.compose();
    this.error.set('');
    this.editing = game?.id ?? '';
    const time = game ? new Date(game.played_at) : defaultTime;
    this.draft.set({
      opponent: game?.opponent ?? null, map: game?.map ?? this.maps()[0],
      played_at: new Date(time.getTime() - time.getTimezoneOffset() * 60000).toISOString().slice(0, 19),
      kind: game?.kind ?? 'scrim', custom_type: game?.custom_type ?? '',
      participants: [...(game?.participants ?? [])],
    });
    this.showDetails();
  }

  toggle(draft: Draft, id: string) {
    const ids = draft.participants;
    if (ids.includes(id)) ids.splice(ids.indexOf(id), 1);
    else ids.push(id);
  }

  save(draft: Draft) {
    return this.run(async () => {
      const input = {
        ...draft, opponent: draft.opponent?.trim() || null, played_at: new Date(draft.played_at).toISOString(),
        custom_type: draft.kind === 'other' ? draft.custom_type?.trim() : null,
      };
      let id = this.editing;
      if (id) await this.api.command('/matches/' + id, 'PUT', input);
      else id = await this.api.call<string>('/matches', 'POST', input);
      this.draft.set(null);
      await this.reload(id);
      this.showDetails();
    });
  }

  archive(game: Game) {
    if (!confirm(this.content.trim()
      ? 'Kommentarentwurf verwerfen und Match archivieren?'
      : 'Match archivieren? Es bleibt per ID lesbar.')) return;
    return this.run(async () => {
      await this.api.command('/matches/' + game.id, 'DELETE');
      await this.reload(game.id);
    });
  }

  compose(comment?: Comment) {
    this.commentId = comment?.id ?? '';
    this.content = comment?.content ?? '';
    this.error.set('');
  }

  post(game: Game) {
    return this.run(async () => {
      const id = this.commentId;
      await this.api.call('/matches/' + game.id + '/comments' + (id ? '/' + id : ''),
        id ? 'PATCH' : 'POST', { content: this.content.trim(), round_number: id ? undefined : this.round()?.number });
      this.compose();
      await this.select(game.id);
    });
  }

  remove(game: Game, comment: Comment) {
    if (!confirm('Kommentar löschen?')) return;
    return this.run(async () => {
      await this.api.command('/matches/' + game.id + '/comments/' + comment.id, 'DELETE');
      if (this.commentId === comment.id) this.compose();
      this.comments.update(items => items.filter(c => c.id !== comment.id));
    });
  }
}
