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

  it('keeps saved lineups visible without exposing coach tools', async () => {
    const {fixture,api} = setup(false);
    await fixture.whenStable();
    expect(api.call).toHaveBeenCalledTimes(1);
    expect(fixture.nativeElement.textContent).toContain('Noch keine gespeicherten');
  });
});
