import { Answer, attendanceLabels, Member } from '../../attendance';
import { Component, inject, signal } from '@angular/core';
import { ActivatedRoute } from '@angular/router';
import { FormsModule } from '@angular/forms';
import { DatePipe, NgTemplateOutlet } from '@angular/common';
import { Api } from '../../api';
import { Artwork, artKey } from '../../artwork';

interface Rule { skill: string; minimum: number; target: number; specialist: number; priority: number }
interface Limit { role: string; min: number; max: number }
interface Duo { first_user: string; second_user: string; first: string; second: string; bonus: number }
interface Evidence extends Duo { record: {games: number; wins: number; losses: number} }
interface Strategy { excluded: string[]; auto_tune: boolean; roles: Limit[]; duos: Duo[]; rules: Rule[]; weights: Record<string, number> }
interface Rating { agent: string; skill: string; baseline: number; value: number; samples: number }
interface Profile { tactical_roles?: Record<string,string>; unavailable: string[]; agent_roles: Record<string,string>; ratings: Rating[]; defaults: Strategy; presets: {name: string; strategy: Strategy}[] }
interface Slot { id: string; premier: boolean; map: string | null; starts_at: string; opponent: string | null; kind: string }
interface Game { id: string; map: string; opponent: string | null; played_at: string; rounds_for: number | null }
interface Pick { user_id: string; agent: string }
interface Saved { id: string; name: string; map: string; event_id: string | null; picks: Pick[] }
interface Lineup {
  picks: (Pick & {rank: string | null; games: number})[];
  score: number; comfort: number; coverage: number; experience: number; familiarity: number;
  model_points: number | null; performance: number; bonus: number; evidence: Evidence[];
  breakdown: {skill: string; total: number; target: number}[];
}
interface Tuning { wins: number; losses: number; changes: {skill:string; percent:number}[] }
interface Output { estimator: "logistic" | "mlp" | null; tuning: Tuning; results: Lineup[]; missing: string[] }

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
  readonly labels: Record<string,string> = {
    minimum:'Minimum',target:'Ziel',specialist:'Spezialist',priority:'Priorität',
    info: 'Info', control: 'Map Control', stall: 'Stall', damage: 'Damage (Util)',
    lineup: 'LineUp (Damage)', deafen: 'Deafen',
    entry: 'Entry', flash: 'Flash', debuff: 'Debuff (HP)', buff: 'Buff', pull: 'Suck', smoke: 'Smoke',
    flank: 'Flankenschutz', molly: 'Molly', reveal: 'Aufdeckung', heal: 'Heilung', stun: 'Stun',
    suppression: 'Unterdrückung', comfort: 'Komfort', coverage: 'Taktik', experience: 'Erfahrung',
    familiarity: 'Gemeinsame Picks', performance: 'Duo-Ergebnisse',
    duelist: 'Duellant', controller: 'Controller', initiator: 'Initiator', sentinel: 'Wächter',
  };
  readonly columns = ['info','stall','lineup','flash','debuff','pull','stun','deafen','entry','smoke','damage'];
  tab = 'Generator';
  map = '';
  maps: string[] = [];
  agents: string[] = [];
  readonly attendanceLabels = attendanceLabels;
  roster: {id: string; name: string; status: Answer}[] = [];
  players: string[] = [];
  locks: Record<string,string> = {};
  bans: string[] = [];
  average = false;
  unrated = false;
  bad = false;
  profile?: Profile;
  settings?: Strategy;
  preset = '';
  saved: Saved[] = [];
  slots: Slot[] = [];
  event = inject(ActivatedRoute).snapshot.queryParamMap.get('event') ?? '';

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
      if (!this.api.team()?.compose) { this.tab = 'Gespeichert'; return; }
      this.maps = (await this.api.call<{maps:string[]}>('/maps')).maps;
      this.agents = (await this.api.call<{agents:string[]}>('/agents')).agents;
      if (!this.slots.some(s => s.id === this.event)) this.event = '';
      await this.useEvent(this.event);
    });
  }

  eventFor(id: string) { return this.slots.find(s => s.id === id); }
  get orderedRules() {
    const rules = this.settings?.rules ?? [];
    const order = (key:string) => this.columns.includes(key) ? this.columns.indexOf(key) : this.columns.length;
    return [...rules].sort((a,b) => order(a.skill) - order(b.skill));
  }

  get focus() {
    return this.orderedRules.filter(r => r.priority > 0).sort((a,b) => b.priority - a.priority);
  }

  get blocked() {
    return [...new Set([...(this.profile?.unavailable ?? []), ...(this.settings?.excluded ?? []), ...this.bans])];
  }

  clearBlockedLocks() {
    for (const id of this.players) if (this.blocked.includes(this.locks[id])) delete this.locks[id];
  }

  get slot() { return this.slots.find(s => s.id === this.event); }

  async useEvent(id: string) {
    const slot = this.slots.find(s => s.id === id);
    const roster = slot
      ? (await this.api.call<Member[]>('/schedule/' + id + '/attendance'))
          .map(({user_id, name, status}) => ({id: user_id, name, status}))
      : (this.api.team()?.teammates ?? []).map(member => ({...member, status: null}));
    const initial = slot ? roster.filter(m => m.status === 'available') : roster;
    await this.useMap(slot?.map || this.map || this.maps[0]);
    this.event = id;
    this.roster = roster;
    this.players = initial.length === 5 ? initial.map(m => m.id) : [];
    this.locks = {};
  }

  changeEvent(id: string) { return this.run(() => this.useEvent(id)); }
  changeMap(map: string) { return this.run(() => this.useMap(map)); }

  private async useMap(map: string) {
    const profile = await this.api.call<Profile>('/compositions/' + map + '/profile');
    if (map !== this.map) this.bans = [];
    this.profile = profile;
    this.map = map;
    this.applyPreset('');
  }

  applyPreset(name: string) {
    this.preset = name;
    this.settings = structuredClone(this.profile?.presets.find(p => p.name === name)?.strategy ?? this.profile?.defaults);
    this.clearBlockedLocks();
  }

  toggle(list: string[], id: string) {
    if (list.includes(id)) list.splice(list.indexOf(id),1);
    else list.push(id);
    if (list === this.players) delete this.locks[id];
    this.clearBlockedLocks();
  }

}
