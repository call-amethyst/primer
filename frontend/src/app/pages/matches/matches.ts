import { DatePipe } from '@angular/common';
import { afterNextRender, Component, ElementRef, Injector, inject, signal } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { FormsModule } from '@angular/forms';
import { Api } from '../../api';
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
interface Comment { id: string; user_id: string; content: string; created_at: string }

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

  games = signal<Game[]>([]);
  maps = signal<string[]>([]);
  current = signal<Game | null>(null);
  comments = signal<Comment[]>([]);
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
    const games = await this.api.list<Game>('/matches');
    this.games.set(games);
    const next = id || games[0]?.id;
    if (next) await this.select(next);
  }

  private async select(id: string) {
    if (!/^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(id)) throw new Error('Ungültige Match-ID.');
    const game = await this.api.call<Game>('/matches/' + id);
    const thread = await this.api.list<Comment>('/matches/' + id + '/comments');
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
        id ? 'PATCH' : 'POST', { content: this.content.trim() });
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
