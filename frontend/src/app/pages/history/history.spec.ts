import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { vi } from 'vitest';
import { Api } from '../../api';
import { HistoryPage } from './history';

describe('Competitive sync', () => {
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
