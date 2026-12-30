import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { vi } from 'vitest';
import { Api, ApiError } from '../../api';
import { Artwork } from '../../artwork';
import { Schedule } from './schedule';

describe('Spielplan', () => {
  const match = {
    id: 'm', starts_at: '2099-01-01T10:00:00Z', ends_at: null, kind: 'scrim',
    map: 'BIND', opponent: 'Visitors', custom_type: null, premier: false, my_status: null,
  };
  const window = {
    ...match, id: 'w', premier: true, kind: 'playoff', map: null, opponent: null,
    starts_at: '2099-01-02T10:00:00Z', ends_at: '2099-01-02T11:00:00Z',
  };
  const roster = [
    { user_id: 'a', name: 'Alex', status: null },
    { user_id: 'b', name: 'Bea', status: 'unavailable' },
  ];

  function setup(event = 'm', rows = [match, window]) {
    const api = {
      team: () => ({ id: 'a', manage_matches: false }),
      list: vi.fn().mockResolvedValue(rows),
      call: vi.fn().mockResolvedValue(roster),
      command: vi.fn().mockResolvedValue(undefined),
    };
    TestBed.configureTestingModule({
      imports: [Schedule],
      providers: [
        provideRouter([]),
        { provide: Api, useValue: api },
        { provide: Artwork, useValue: { load: vi.fn(), get: () => undefined } },
        { provide: ActivatedRoute, useValue: { snapshot: { queryParamMap: convertToParamMap({ event }) } } },
      ],
    });
    const fixture = TestBed.createComponent(Schedule);
    return { api, fixture, page: fixture.componentInstance, el: fixture.nativeElement as HTMLElement };
  }

  it('opens the requested Premier window without fabricating a map or match link', async () => {
    const { api, fixture, el } = setup('w');
    await fixture.whenStable();
    expect(api.call).toHaveBeenCalledWith('/schedule/w/attendance');
    expect(el.textContent).toContain('Premier · Playoff');
    expect(el.textContent).toContain('Map noch offen');
    expect(el.textContent).toContain('Qualifikation');
    expect(el.querySelector('a')).toBeNull();
  });

  it('ignores a late roster from a previously selected match', async () => {
    const { api, fixture, page } = setup();
    await fixture.whenStable();
    let resolve!: (rows: typeof roster) => void;
    const pending = new Promise<typeof roster>(done => { resolve = done; });
    api.call.mockReturnValueOnce(pending);
    const first = page.select(page.events()[0]);
    await page.select(page.events()[1]);
    resolve([]);
    await first;
    expect(page.members()).toEqual(roster);
    expect(page.current()?.id).toBe('w');
  });

  it('hides expired events and shows the empty state', async () => {
    const { fixture, api, el } = setup('m', [{ ...match, starts_at: '2000-01-01T00:00:00Z' }]);
    await fixture.whenStable();
    expect(api.call).not.toHaveBeenCalled();
    expect(el.textContent).toContain('Keine anstehenden Termine');
  });
});
