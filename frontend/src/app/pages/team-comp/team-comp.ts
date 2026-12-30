import { Answer, attendanceLabels, Member } from '../../attendance';
import { Component, inject, signal } from '@angular/core';
import { ActivatedRoute } from '@angular/router';
import { FormsModule } from '@angular/forms';
import { DatePipe, NgTemplateOutlet } from '@angular/common';
import { Api } from '../../api';
import { Artwork, artKey } from '../../artwork';

interface Slot { id: string; premier: boolean; map: string | null; starts_at: string; opponent: string | null; kind: string }
interface Pick { user_id: string; agent: string }
interface Saved { id: string; name: string; map: string; event_id: string | null; picks: Pick[] }

@Component({
  selector: 'app-team-comp',
  imports: [FormsModule, DatePipe, NgTemplateOutlet],
  templateUrl: './team-comp.html',
  styleUrl: './team-comp.scss',
})
export class TeamComp {
  readonly api = inject(Api);
  readonly art = inject(Artwork);
  readonly busy = signal(false);
  readonly error = signal('');
  readonly notice = signal('');
  saved: Saved[] = [];
  slots: Slot[] = [];

  constructor() {
    this.art.load('agents');
    this.art.load('maps');
    void this.load();
  }

  async run(action: () => Promise<void>) {
    if (this.busy()) return;
    this.error.set('');
    this.notice.set('');
    this.busy.set(true);
    try { await action(); }
    catch (e) { this.error.set((e as Error).message); }
    finally { this.busy.set(false); }
  }

  load() {
    return this.run(async () => {
      this.saved = await this.api.call<Saved[]>('/compositions');
      if (this.api.team()?.compose || this.saved.some(s => s.event_id)) {
        this.slots = await this.api.list<Slot>('/schedule');
      }
    });
  }

  eventFor(id: string) { return this.slots.find(s => s.id === id); }
}
