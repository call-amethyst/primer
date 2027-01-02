import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { vi } from 'vitest';
import { Api } from '../../api';
import { Artwork } from '../../artwork';
import { fallbackActs, parseActs, SeasonCalendar, seasonIndex } from './seasons';
import { Matches } from './matches';

describe('Manual matches', () => {
  const id = '11111111-1111-4111-8111-111111111111';

  async function setup(withHistory = false, match?: string) {
    const game = { id, kind: 'scrim', played_at: '2030-01-01T10:00:00Z', participants: [], map: 'BIND', opponent: 'Visitors' };
    const games = withHistory ? [
      { ...game, played_at: '2025-11-11T00:00:00Z' },
      { ...game, id: '22222222-2222-4222-8222-222222222222', played_at: '2025-02-01T00:00:00Z' },
    ] : [game];
    const api = {
      team: () => ({ manage_matches: true, teammates: [] }),
      list: vi.fn(async (path: string) => path === '/matches' ? games : []),
      call: vi.fn(async (path: string) => {
        if (path === '/maps') return { maps: ['BIND'] };
        return path === '/matches' ? id : games.find(g => path.endsWith(g.id));
      }),
      command: vi.fn(),
    };
    TestBed.configureTestingModule({
      imports: [Matches],
      providers: [
        provideRouter([]),
        { provide: SeasonCalendar, useValue: { load: async () => fallbackActs } },
        { provide: Api, useValue: api },
        { provide: Artwork, useValue: { load: vi.fn(), get: () => 'map.png' } },
        { provide: ActivatedRoute, useValue: { snapshot: { queryParamMap: convertToParamMap({match}) } } },
      ],
    });
    const fixture = TestBed.createComponent(Matches);
    const el: HTMLElement = fixture.nativeElement;
    await fixture.whenStable();
    const details = el.querySelector<HTMLElement>('.details')!;
    details.scrollIntoView = vi.fn();
    return { fixture, api, el, page: fixture.componentInstance };
  }

  it('attaches the selected round to new comments and filters the thread', async () => {
    const {page,api} = await setup();
    const round = {number: 7, won: true, red_ours: false, site: 'A', outcome: 'Elimination', events: []};
    page.rounds.set([round]);
    page.round.set(round);
    const item = {id, user_id: 'p', created_at: '', content: 'Save'};
    page.comments.set([{...item, round_number:null},{...item, round_number:7}]);
    expect(page.visible()).toHaveLength(1);
    page.content = 'Retake';
    await page.post(page.current()!);
    expect(api.call).toHaveBeenCalledWith('/matches/' + id + '/comments','POST',{content:'Retake',round_number:7});
  });

  it('filters by Act, season and all history without losing a linked match', async () => {
    const {fixture, page, el} = await setup(true, '22222222-2222-4222-8222-222222222222');
    const select = el.querySelector<HTMLSelectElement>('.season select')!;
    expect(select.value).toBe('V25:I');
    expect(page.games()).toHaveLength(1);
    select.value = 'V25:VI';
    select.dispatchEvent(new Event('change'));
    await fixture.whenStable();
    expect(page.current()?.id).toBe(id);
    expect(select.value).toBe('V25:VI');
    select.value = 'V25';
    await page.changePeriod(select);
    expect(page.games()).toHaveLength(2);
    select.value = 'all';
    await page.changePeriod(select);
    await page.refresh();
    expect(page.period()).toBe('all');
  });

  it('keeps unsaved comments when a switch is cancelled', async () => {
    const {page, el} = await setup(true);
    const select = el.querySelector<HTMLSelectElement>('.season select')!;
    const before = page.period();
    page.content = 'Entwurf';
    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
    try {
      select.value = before === 'V25:I' ? 'V25:VI' : 'V25:I';
      await page.changePeriod(select);
      expect(select.value).toBe(before);
      expect(page.content).toBe('Entwurf');
    } finally { confirm.mockRestore(); }
  });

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

describe('VALORANT seasons', () => {
  it('uses UTC boundaries and includes future and unassigned matches', () => {
    const games = ['2035-02-01', '2027-01-06T01:00:00+01:00', '2027-01-05T23:59:59Z']
      .map(played_at => ({played_at}));
    const index = seasonIndex(games, fallbackActs, Date.parse('2026-12-25'));
    expect(index.initial).toBe('V26:VI');
    expect(index.periods.get('V26:VI')).toEqual([games[2]]);
    expect(index.periods.get('V27:I')).toEqual([games[1]]);
    expect(index.periods.get('other')).toEqual([games[0]]);
    expect(index.periods.get('all')).toEqual(games);
  });

  it('groups half-year calendars under the same season and ignores parent entries', () => {
    const parent = { uuid:'one', displayName:'V28', type:null, parentUuid:null,
      startTime:'2028-01-01', endTime:'2028-12-31' };
    const act = { ...parent, type:'EAresSeasonType::Act', displayName:'ACT I',
      parentUuid:'one', uuid:'a', endTime:'2028-06-01' };
    const acts = parseActs([parent, {...parent,uuid:'two'}, act,
      {...act, parentUuid:'two', uuid:'b', displayName:'ACT IV', startTime:'2028-06-01', endTime:'2028-10-01'}]);
    const games = [{played_at:'2028-02-01'}, {played_at:'2028-09-01'}];
    const index = seasonIndex(games, acts, Date.parse('2028-07-01'));
    expect(index.groups).toHaveLength(1);
    expect(index.periods.get('V28')).toEqual(games);
    expect(index.initial).toBe('V28:IV');
  });
});
