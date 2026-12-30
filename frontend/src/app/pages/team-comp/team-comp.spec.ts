import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { vi } from 'vitest';
import { Api } from '../../api';
import { Artwork } from '../../artwork';
import { TeamComp } from './team-comp';

describe('TeamComp', () => {
  function setup(compose = true) {
    const teammates = Array.from({length:5}, (_,i) => ({id:String(i), name:'Player '+i}));
    const api = {
      team: () => ({ teammates, compose, coach:false }),
      call: vi.fn(async (path:string) => {
        if (path === '/compositions') return [];
        if (path === '/schedule/m/attendance') {
          return ['available','unknown','unavailable',null,null,null].map((status,i) => ({
            user_id: String(i), name: 'Player '+i, status,
          }));
        }
        if (path === '/maps') return {maps:['BIND']};
        if (path === '/agents') return {agents:['JETT','SOVA']};
        if (path === '/compositions/generate') return {results:[],missing:[]};
        return {unavailable:["MIKS"],ratings:[],presets:[],defaults:{excluded:[],auto_tune:true,roles:[{role:"controller",min:0,max:5}],duos:[],rules:[],weights:{comfort:15,coverage:50,performance:20,experience:10,familiarity:5}}};
      }),
      list: vi.fn().mockResolvedValue([]),
    };
    TestBed.configureTestingModule({
      imports:[TeamComp],
      providers:[provideRouter([]),{provide:Api,useValue:api},{provide:Artwork,useValue:{load:vi.fn(),get:vi.fn()}}],
    });
    const fixture = TestBed.createComponent(TeamComp);
    return {fixture,page:fixture.componentInstance,api};
  }

  it('shows all replies and lets a planner include anyone in an event lineup', async () => {
    const {fixture,page,api} = setup();
    await fixture.whenStable();
    page.slots = [{id:'m',map:'BIND',starts_at:'2030-01-01T10:00:00Z',opponent:null,kind:'scrim',premier:false}];
    await page.changeEvent('m');
    fixture.detectChanges();
    const roster: HTMLElement = fixture.nativeElement.querySelector('#players');
    for (const label of ['Dabei','Noch unsicher','Kann nicht','Offen']) {
      expect(roster.textContent).toContain(label);
    }
    const boxes = roster.querySelectorAll<HTMLInputElement>('input[type=checkbox]');
    expect(boxes).toHaveLength(6);
    Array.from(boxes).slice(1).forEach(box => box.click());
    expect(page.players).toEqual(['1','2','3','4','5']);
    await page.generate();
    expect(api.call).toHaveBeenLastCalledWith('/compositions/generate','POST',
      expect.objectContaining({event_id:'m',players:page.players.map(user_id => ({user_id,lock:null}))}));
  });

  it('starts with five players and blocks conflicting locks', async () => {
    const {fixture,page,api} = setup();
    await fixture.whenStable();
    expect(page.players).toHaveLength(5);
    page.locks = {'0':'JETT','1':'JETT'};
    await page.generate();
    expect(page.error()).toContain('einmal');
    page.locks = {'1':'SOVA'};
    await page.generate();
    expect(api.call).toHaveBeenLastCalledWith('/compositions/generate','POST',
      expect.objectContaining({map:'BIND',allow_bad:false,allow_unrated:false}));
  });

  it('explains why a wall controller needs a primary smoke slot', async () => {
    const {fixture,page} = setup();
    await fixture.whenStable();
    page.profile!.tactical_roles = {VIPER:'slicer_controller', HARBOR:'slicer_controller', OMEN:'fighter_controller'};
    page.settings!.roles[0].max = 1;
    page.locks = {'0':'VIPER'};
    await page.generate();
    expect(page.error()).toContain('Controller-Maximum');
    page.settings!.roles[0].max = 2;
    expect(page.smokeConflict).toBe(false);
    page.locks['1'] = 'HARBOR';
    expect(page.smokeConflict).toBe(true);
    page.locks['1'] = 'OMEN';
    expect(page.smokeConflict).toBe(false);
  });

  it('checks role capacity and treats reversed pairs as duplicates', async () => {
    const {fixture,page} = setup();
    await fixture.whenStable();
    expect(page.invalidLimits).toBe(false);
    page.settings!.roles[0].max = 1;
    expect(page.invalidLimits).toBe(true);
    page.first = 'JETT';
    page.second = 'SOVA';
    page.addDuo();
    expect(page.settings!.duos).toHaveLength(0);
    page.firstUser = '0';
    page.secondUser = '1';
    page.addDuo();
    page.firstUser = '1';
    page.secondUser = '0';
    page.first = 'SOVA';
    page.second = 'JETT';
    page.addDuo();
    expect(page.settings!.duos).toHaveLength(1);
    page.secondUser = '2';
    page.addDuo();
    expect(page.settings!.duos).toHaveLength(2);
    page.applyPreset('');
    expect(page.settings!.duos).toHaveLength(0);
    expect(page.invalidLimits).toBe(false);
  });

  it('keeps map bans, preset exclusions and temporary bans separate', async () => {
    const {fixture,page} = setup();
    await fixture.whenStable();
    page.locks = {'0':'JETT'};
    page.toggle(page.settings!.excluded,'JETT');
    expect(page.locks['0']).toBeUndefined();
    page.toggle(page.bans,'SOVA');
    expect(page.blocked).toEqual(['MIKS','JETT','SOVA']);
    page.applyPreset('');
    expect(page.blocked).toEqual(['MIKS','SOVA']);
    await page.changeMap('HAVEN');
    expect(page.blocked).toEqual(['MIKS']);
  });

  it('keeps saved lineups visible without exposing coach tools', async () => {
    const {fixture,api} = setup(false);
    await fixture.whenStable();
    expect(api.call).toHaveBeenCalledTimes(1);
    expect(fixture.nativeElement.textContent).toContain('Noch keine gespeicherten');
  });
});
