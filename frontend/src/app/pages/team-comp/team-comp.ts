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
interface Evidence extends Duo { record: {ranked?: number; games: number; wins: number; losses: number} }
interface Strategy { excluded: string[]; auto_tune: boolean; roles: Limit[]; duos: Duo[]; rules: Rule[]; weights: Record<string, number> }
interface Rating { agent: string; skill: string; baseline: number; value: number; samples: number }
interface Profile { tactical_roles?: Record<string,string>; unavailable: string[]; agent_roles: Record<string,string>; ratings: Rating[]; defaults: Strategy; presets: {name: string; strategy: Strategy}[] }
interface Slot { id: string; premier: boolean; map: string | null; starts_at: string; opponent: string | null; kind: string }
interface Game { id: string; map: string; opponent: string | null; played_at: string; rounds_for: number | null }
interface Pick { user_id: string; agent: string }
interface Saved { id: string; name: string; map: string; event_id: string | null; picks: Pick[] }
interface Lineup {
  picks: (Pick & {rank: string | null; games: number; competitive_games: number; history_delta: number})[];
  score: number; comfort: number; coverage: number; experience: number; familiarity: number;
  model_points: number | null; performance: number; bonus: number; evidence: Evidence[];
  breakdown: {skill: string; total: number; target: number}[];
}
interface Tuning { ranked_samples: number; ranked_validated: boolean; wins: number; losses: number; changes: {skill:string; percent:number}[] }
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
  readonly output = signal<Output | null>(null);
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
  readonly jobs: Record<string,string> = {
    movement_duelist: 'Movement', fighter_duelist: 'Fighter',
    info_initiator: 'Info', support_initiator: 'Support',
    support_controller: 'Support', fighter_controller: 'Fighter', slicer_controller: 'Wall',
    info_sentinel: 'Info', wall_sentinel: 'Blockade', fighter_sentinel: 'Fighter',
    hybrid: 'Hybrid', flex: 'Flex',
  };

  job(agent: string) {
    const key = this.profile?.tactical_roles?.[agent];
    return key ? this.jobs[key] : undefined;
  }

  get smokeConflict() {
    const roles = this.profile?.tactical_roles;
    if (!roles) return false;
    const locked = this.players.map(id => roles[this.locks[id]]);
    const walls = locked.filter(role => role === 'slicer_controller').length;
    const max = this.settings?.roles.find(limit => limit.role === 'controller')?.max ?? 5;
    return walls > 0 && (walls >= max || (locked.filter(Boolean).length === 5 &&
      !locked.some(role => role === 'support_controller' || role === 'fighter_controller')));
  }

  readonly ranks: Record<string,string> = { MAIN:'Erste Wahl', GOOD:'Gut', AVERAGE:'Situativ', BAD:'Notfall', NOT_PLAYED:'Noch nie gespielt' };
  readonly factors = ['comfort','coverage','experience','familiarity','performance'] as const;
  readonly ruleFields = ['minimum','target','specialist','priority'] as const;
  readonly descriptions: Record<string,string> = {
    info: 'Recon und Map-Info. Stufe 1 für passive Flankenüberwachung, Stufe 2 für aktive Aufklärung nach vorne.',
    stall: 'Verzögerung, einschließlich Verlangsamung.',
    lineup: 'Schaden durch vorbereitete Lineups.',
    flash: 'Flash und Nearsight.',
    debuff: 'Vulnerable und Decay.',
    pull: 'Gegner zusammenziehen oder versetzen.',
    stun: 'Betäubung und Erschütterung.',
    deafen: 'Gegner vorübergehend taub machen.',
    entry: 'Den Einstieg eröffnen und Raum schaffen.',
    smoke: 'Sichtlinien blockieren.',
    damage: 'Direkter Schaden durch Fähigkeiten.',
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
  firstUser = '';
  secondUser = '';
  first = '';
  second = '';
  preset = '';
  title = '';
  saved: Saved[] = [];
  slots: Slot[] = [];
  event = inject(ActivatedRoute).snapshot.queryParamMap.get('event') ?? '';
  games: Game[] = [];
  review = '';
  played: string[] = [];
  agent = '';
  skill = 'info';
  value: number | null = null;
  cells = new Map<string,Rating>();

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
      if (this.api.team()?.coach) {
        this.games = (await this.api.list<Game>('/matches')).filter(g => g.rounds_for != null);
      }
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

  get invalidRules() {
    return this.settings?.rules.some(r => this.ruleFields.some(k => !Number.isInteger(r[k]) || r[k] < 0)
      || r.target < 1 || r.target > 500 || r.minimum > r.target || r.priority > 10
      || r.specialist > Math.min(r.target,100)) ||
      this.factors.some(k => {
        const value = this.settings?.weights[k] ?? NaN;
        return !Number.isInteger(value) || value < (k==='comfort'?1:0) || value > 100;
      });
  }

  get invalidStrategy() { return this.invalidLimits || this.invalidBonus || this.invalidRules; }

  clearBlockedLocks() {
    for (const id of this.players) if (this.blocked.includes(this.locks[id])) delete this.locks[id];
    this.output.set(null);
  }

  get slot() { return this.slots.find(s => s.id === this.event); }
  get pool() { return this.review ? this.played : this.agents; }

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
    this.review = '';
    this.buildMatrix();
  }

  buildMatrix() {
    this.cells = new Map(this.profile?.ratings.map(r => [r.agent + ':' + r.skill, r]));
    this.choose(this.pool[0] ?? '', this.skill);
  }

  applyPreset(name: string) {
    this.firstUser = this.secondUser = this.first = this.second = '';
    this.preset = name;
    this.settings = structuredClone(this.profile?.presets.find(p => p.name === name)?.strategy ?? this.profile?.defaults);
    this.clearBlockedLocks();
  }

  get invalidLimits() {
    const roles = this.settings?.roles ?? [];
    return roles.some(r => !Number.isInteger(r.min) || !Number.isInteger(r.max) ||
      r.min < 0 || r.max > 5 || r.min > r.max) ||
      roles.reduce((sum,r) => sum + r.min, 0) > 5 || roles.reduce((sum,r) => sum + r.max, 0) < 5;
  }

  get invalidBonus() {
    return this.settings?.duos.some(d => !Number.isInteger(d.bonus) || d.bonus < 1 || d.bonus > 10);
  }

  get duplicateDuo() {
    return !this.firstUser || !this.secondUser || this.firstUser === this.secondUser ||
      this.first === this.second || this.settings?.duos.some(d =>
        [d.first_user, d.second_user].includes(this.firstUser) &&
        [d.first_user, d.second_user].includes(this.secondUser) &&
        [d.first, d.second].includes(this.first) && [d.first, d.second].includes(this.second));
  }

  doubleDash() {
    this.first = 'JETT';
    this.second = 'WAYLAY';
  }

  addDuo() {
    if (!this.settings || !this.first || !this.second || this.duplicateDuo || this.settings.duos.length >= 30) return;
    this.settings.duos.push({first_user:this.firstUser, second_user:this.secondUser, first:this.first, second:this.second, bonus:5});
    this.firstUser = this.secondUser = this.first = this.second = '';
    this.output.set(null);
  }

  storePreset(remove = false) {
    const name = this.preset.trim();
    if (!name || !this.settings) return;
    const path = '/compositions/' + this.map + '/strategies';
    return this.run(async () => {
      if (remove) await this.api.command(path + '/' + encodeURIComponent(name), 'DELETE');
      else await this.api.command(path, 'PUT', {name, strategy:this.settings});
      await this.useMap(this.map);
      if (!remove) this.applyPreset(name);
      this.notice.set(remove ? 'Strategie gelöscht.' : 'Strategie gespeichert.');
    });
  }

  toggle(list: string[], id: string) {
    if (list.includes(id)) list.splice(list.indexOf(id),1);
    else list.push(id);
    if (list === this.players) delete this.locks[id];
    this.clearBlockedLocks();
  }

  private request(lineup?: Lineup) {
    return {
      map:this.map, strategy:this.settings, event_id:this.event || null, bans:this.bans,
      allow_average:this.average, allow_unrated:this.unrated, allow_bad:this.bad,
      players:this.players.map(user_id => ({
        user_id, lock:lineup?.picks.find(p => p.user_id === user_id)?.agent || this.locks[user_id] || null,
      })),
    };
  }

  generate() {
    this.output.set(null);
    if (this.smokeConflict) {
      this.error.set('Viper und Harbor brauchen einen Controller mit regulären Smokes. Prüfe feste Picks und das Controller-Maximum unter Rollen & Duos.');
      return;
    }
    const locked = this.players.map(id => this.locks[id]).filter(Boolean);
    if (new Set(locked).size !== locked.length || locked.some(a => this.blocked.includes(a))) {
      this.error.set('Jeder feste Agent muss frei sein und darf nur einmal vorkommen.');
      return;
    }
    return this.run(async () => {
      this.output.set(await this.api.call<Output>('/compositions/generate','POST',this.request()));
      this.tab = 'Vorschläge';
    });
  }

  useLineup(row: Lineup) {
    this.tab = 'Generator';
    this.locks = Object.fromEntries(row.picks.map(p => [p.user_id,p.agent]));
    this.output.set(null);
    this.notice.set('Alle fünf Picks fixiert. Ändere einzelne Picks und berechne erneut.');

  }

  save(row: Lineup) {
    return this.run(async () => {
      await this.api.call('/compositions','POST',{name:this.title.trim(),request:this.request(row)});
      this.saved = await this.api.call<Saved[]>('/compositions');
      this.notice.set('Aufstellung gespeichert.');
      this.title = '';
      this.tab = 'Gespeichert';
    });
  }

  remove(comp: Saved) {
    if (!confirm('Aufstellung löschen?')) return;
    return this.run(async () => {
      await this.api.command('/compositions/' + comp.id,'DELETE');
      this.saved = this.saved.filter(c => c.id !== comp.id);
    });
  }

  selectReview(id: string) {
    return this.run(async () => {
      if (id) {
        const detail = await this.api.call<{scoreboard:{ours:boolean;agent:string}[]}>('/matches/'+id);
        this.played = detail.scoreboard.filter(s => s.ours).map(s => artKey(s.agent)).filter(a => this.agents.includes(a));
      }
      this.review = id;
      this.choose(this.pool[0] ?? '',this.skill);
    });
  }

  choose(agent:string,skill:string) {
    this.agent = agent;
    this.skill = skill;
    this.value = this.review ? null : this.cells.get(agent+':'+skill)?.baseline ?? null;
  }

  edit() {
    return this.run(async () => {
      await this.api.command('/compositions/capabilities','PUT',{
        agent:this.agent,skill:this.skill,value:this.value,match_id:this.review || null,
      });
      this.output.set(null);
      this.profile = await this.api.call<Profile>('/compositions/' + this.map + '/profile');
      this.cells = new Map(this.profile.ratings.map(r => [r.agent + ':' + r.skill, r]));
      this.choose(this.agent,this.skill);
      this.notice.set('Bewertung gespeichert.');
    });
  }
}
