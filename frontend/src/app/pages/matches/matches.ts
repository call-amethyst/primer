import { DatePipe } from '@angular/common';
import { afterNextRender, Component, ElementRef, Injector, inject, signal } from '@angular/core';
import { ActivatedRoute } from '@angular/router';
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

@Component({
  selector: 'app-matches',
  imports: [FormsModule, DatePipe],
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
  current = signal<Game | null>(null);
  busy = signal(false);
  error = signal('');
  lookup = '';

  constructor() {
    this.art.load('maps');
    const params = inject(ActivatedRoute).snapshot.queryParamMap;
    void this.run(async () => {
      await this.reload(params.get('match') ?? undefined);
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
    const games = await this.api.list<Game>('/matches');
    this.games.set(games);
    const next = id || games[0]?.id;
    if (next) await this.select(next);
  }

  private async select(id: string) {
    if (!/^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(id)) throw new Error('Ungültige Match-ID.');
    const game = await this.api.call<Game>('/matches/' + id);
    this.current.set(game);
  }

  open(id: string) {
    return this.run(async () => {
      await this.select(id.trim());
      this.showDetails();
    });
  }

  refresh() {
    return this.run(() => this.reload(this.current()?.id));
  }

}
