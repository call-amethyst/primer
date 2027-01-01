import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { vi } from 'vitest';
import { Api } from '../../api';
import { HistoryPage } from './history';

describe('Competitive sync', () => {
  it('shows the oldest imported game separately from archive discovery', async () => {
    const source = {user_id:'u', active:true, games:1, pending:3,
      oldest_played_at:'2025-03-04T12:00:00Z', archive_page:11};
    const api = {
      team: () => ({admin:true, teammates:[]}), name: () => 'Amy',
      call: async (path: string) => path === '/users'
        ? [] : {configured:true, sources:[source], profiles:[]},
    };
    TestBed.configureTestingModule({imports:[HistoryPage], providers:[provideRouter([]),{provide:Api,useValue:api}]});
    const fixture = TestBed.createComponent(HistoryPage);
    await fixture.whenStable();
    expect(fixture.nativeElement.textContent).toContain('04.03.2025');
    expect(fixture.nativeElement.textContent).toContain('Seite 11');
  });

  it('requires confirmation and reuses an existing Premier link', async () => {
    const source = {user_id:'u',linked:true,active:false,games:0,pending:0,last_poll:null,problem:null};
    const api = {
      team: () => ({admin:true, teammates:[]}), name: () => 'Amy',
      call: vi.fn(async (path: string) => path === '/users'
        ? [{id:'u', riot_name:'Amy#EU'}]
        : { configured:true, sources:[source], profiles:[] }),
      command: vi.fn().mockResolvedValue(undefined),
    };
    TestBed.configureTestingModule({imports:[HistoryPage], providers:[provideRouter([]),{provide:Api,useValue:api}]});
    const fixture = TestBed.createComponent(HistoryPage);
    const page = fixture.componentInstance;
    await fixture.whenStable();
    page.select('u');
    expect(page.riot).toBe('Amy#EU');
    await page.change('start',source);
    expect(api.command).not.toHaveBeenCalled();
    page.consent = true;
    await page.change('start',source);
    expect(api.command).toHaveBeenCalledWith('/history/players/u','PUT',{confirmed:true,riot_id:null});
    expect(page.consent).toBe(false);
  });
});
