import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { vi } from 'vitest';
import { Api } from './api';

describe('team API', () => {
  const id = '11111111-1111-4111-8111-111111111111';
  const session = { user_id: id, access_token: 'access', refresh_token: 'refresh' };
  const path = '/matches/' + id + '/comments';
  beforeEach(() => {
    TestBed.configureTestingModule({ providers: [provideRouter([])] });
  });
  afterEach(() => { vi.unstubAllGlobals(); });

  it.each([true, false])('limits request metadata to allowlisted accounts (%s)', async diagnostics => {
    const fetch = vi.fn()
      .mockResolvedValueOnce(Response.json(session))
      .mockResolvedValueOnce(Response.json({ id, diagnostics }))
      .mockResolvedValueOnce(Response.json({ content: 'private fixture' }));
    vi.stubGlobal('fetch', fetch);
    const api = TestBed.inject(Api);
    await api.login('name', 'password');
    await api.call(path, 'POST', { content: 'private fixture' });
    expect(api.log()).toEqual(diagnostics ? ['POST /api/v1/matches/:id/comments · 200'] : []);
  });

  it('shares token rotation across concurrent requests', async () => {
    const fetch = vi.fn(async (url: string, init: RequestInit) => {
      if (url.endsWith('/login')) return Response.json(session);
      if (url.endsWith('/team')) return Response.json({ id });
      if (url.endsWith('/refresh')) return Response.json({ ...session, access_token: 'new' });
      return new Headers(init.headers).get('Authorization') === 'Bearer new'
        ? Response.json([]) : new Response(null, { status: 401 });
    });
    vi.stubGlobal('fetch', fetch);
    const api = TestBed.inject(Api);
    await api.login('name', 'password');
    expect(await Promise.all([api.call(path), api.call(path)])).toEqual([[], []]);
    expect(fetch.mock.calls.filter(([url]) => url.endsWith('/refresh'))).toHaveLength(1);
  });
});
