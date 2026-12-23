import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import { Api } from '../../api';
import { Artwork } from '../../artwork';
import { Rankings } from './rankings';

describe('Rankings', () => {
  it('restores the global choice after clearing a map override', async () => {
    const responses: Record<string, unknown> = {
      '/maps': {maps: ['BIND']},
      '/agents': {agents: ['JETT']},
      '/ranks': {ranks: ['GOOD', 'NOT_PLAYED']},
      '/global-rankings': [{agent: 'JETT', rank: 'GOOD'}],
      '/users/me/BIND/rankings': {rankings: [{agent: 'JETT', rank: 'NOT_PLAYED'}]},
    };
    const api = {call: async (path: string) => responses[path], command: vi.fn()};
    TestBed.configureTestingModule({
      imports: [Rankings],
      providers: [
        {provide: Api, useValue: api},
        {provide: Artwork, useValue: {load: vi.fn(), get: vi.fn()}},
      ],
    });
    const fixture = TestBed.createComponent(Rankings);
    const page = fixture.componentInstance;
    await fixture.whenStable();
    expect(page.values()['JETT']).toBe('GOOD');
    await page.choose('BIND');
    expect(page.values()['JETT']).toBe('NOT_PLAYED');
    page.selected.set('JETT');
    await page.rate('');
    expect(api.command).toHaveBeenCalledWith('/users/me/BIND/rankings/JETT', 'DELETE');
    expect(page.values()['JETT']).toBe('GOOD');
  });
});
