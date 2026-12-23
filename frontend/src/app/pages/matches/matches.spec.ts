import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { vi } from 'vitest';
import { Api } from '../../api';
import { Artwork } from '../../artwork';
import { Matches } from './matches';

describe('Manual matches', () => {
  const id = '11111111-1111-4111-8111-111111111111';

  async function setup() {
    const game = { id, kind: 'scrim', played_at: '2030-01-01T10:00:00Z', participants: [], map: 'BIND', opponent: 'Visitors' };
    const api = {
      team: () => ({ manage_matches: true, teammates: [] }),
      list: vi.fn(async (path: string) => path === '/matches' ? [game] : []),
      call: vi.fn(async (path: string) => {
        if (path === '/maps') return { maps: ['BIND'] };
        return path === '/matches' ? id : game;
      }),
      command: vi.fn(),
    };
    TestBed.configureTestingModule({
      imports: [Matches],
      providers: [
        provideRouter([]),
        { provide: Api, useValue: api },
        { provide: Artwork, useValue: { load: vi.fn(), get: () => 'map.png' } },
        { provide: ActivatedRoute, useValue: { snapshot: { queryParamMap: convertToParamMap({}) } } },
      ],
    });
    const fixture = TestBed.createComponent(Matches);
    const el: HTMLElement = fixture.nativeElement;
    await fixture.whenStable();
    const details = el.querySelector<HTMLElement>('.details')!;
    details.scrollIntoView = vi.fn();
    return { fixture, api, el, page: fixture.componentInstance };
  }

  it('creates a scrim without asking for an opponent', async () => {
    const { fixture, api, el, page } = await setup();
    page.edit();
    await fixture.whenStable();
    expect(el.querySelector('[name=opponent]')).toBeNull();
    expect(el.querySelector('.opponent')?.textContent).toContain('Gegner offen');
    await page.save(page.draft()!);
    expect(api.call).toHaveBeenCalledWith('/matches', 'POST', expect.objectContaining({ opponent: null }));
  });

  it('allows clearing a known opponent when editing', async () => {
    const { api, page } = await setup();
    page.edit(page.current()!);
    await page.save({ ...page.draft()!, opponent: '   ' });
    expect(api.command).toHaveBeenCalledWith('/matches/' + id, 'PUT', expect.objectContaining({ opponent: null }));
  });
});
