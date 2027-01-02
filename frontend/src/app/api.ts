import { Injectable, inject, signal } from '@angular/core';
import { Router } from '@angular/router';

interface Session {
  user_id: string;
  access_token: string;
  refresh_token: string;
}
export interface Team {
  id: string;
  name: string;
  admin: boolean;
  manage_matches: boolean;
  moderate: boolean;
  compose: boolean;
  coach: boolean;
  diagnostics: boolean;
  teammates: { id: string; name: string }[];
}

export class ApiError extends Error {
  constructor(readonly status: number) {
    const messages: Record<number, string> = {
      400: 'Bitte prüfe deine Eingaben.',
      401: 'Bitte melde dich erneut an.',
      403: 'Dafür fehlt dir die Berechtigung.',
      404: 'Der Eintrag ist nicht mehr verfügbar.',
      409: 'Die Änderung steht im Konflikt mit vorhandenen Daten.',
      422: 'Bitte prüfe das Format deiner Eingaben.',
    };
    super(messages[status] ?? 'Der Server ist nicht erreichbar. Bitte versuche es erneut.');
  }
}

@Injectable({ providedIn: 'root' })
export class Api {
  private router = inject(Router);
  private session?: Session;
  private generation = 0;
  private refreshing?: Promise<void>;
  readonly team = signal<Team | null>(null);
  readonly log = signal<string[]>([]);

  name(id: string) {
    return this.team()?.teammates.find(m => m.id === id)?.name ?? id;
  }

  private async request(url: string, method: string, body?: unknown, session?: Session): Promise<Response> {
    const headers = new Headers();
    if (session) headers.set('Authorization', 'Bearer ' + session.access_token);
    if (body !== undefined) headers.set('Content-Type', 'application/json');
    const response = await fetch(url, {
      method, headers, body: JSON.stringify(body), cache: 'no-store',
    }).catch(() => { throw new ApiError(0); });
    if (session && this.session === session && this.team()?.diagnostics) {
      const path = url.split('?')[0].replace(/[a-f0-9-]{36}/gi, ':id');
      this.log.update(rows => [method + ' ' + path + ' · ' + response.status, ...rows.slice(0, 39)]);
    }
    if (!response.ok) throw new ApiError(response.status);
    return response;
  }

  private async json<T>(response: Response): Promise<T> {
    if (response.status === 204) throw new Error('Die API hat keine Daten zurückgegeben.');
    return response.json();
  }

  async register(data: { invitation: string; name: string; riot_name: string; password: string }) {
    await this.request('/api/auth/register', 'POST', data);
  }

  async login(riot_name: string, password: string) {
    const session = await this.json<Session>(await this.request('/api/auth/login', 'POST', { riot_name, password }));
    const team = await this.json<Team>(await this.request('/api/v1/team', 'GET', undefined, session));
    this.generation++;
    this.session = session;
    this.log.set([]);
    this.team.set(team);
  }

  logout() {
    this.generation++;
    this.session = undefined;
    this.refreshing = undefined;
    this.team.set(null);
    this.log.set([]);
    void this.router.navigateByUrl('/login');
  }

  private async rotate(previous: Session) {
    const { user_id, refresh_token } = previous;
    try {
      const next = await this.json<Session>(await this.request('/api/auth/refresh', 'POST', { user_id, refresh_token }));
      if (this.session !== previous) throw new ApiError(401);
      this.session = next;
    } catch (error) {
      if (this.session === previous) this.logout();
      throw error;
    }
  }

  async call<T>(path: string, method = 'GET', body?: unknown): Promise<T> {
    return this.json<T>(await this.authorized(path, method, body));
  }

  async command(path: string, method: 'PUT' | 'DELETE', body?: unknown): Promise<void> {
    await this.authorized(path, method, body);
  }

  private async authorized(path: string, method: string, body?: unknown): Promise<Response> {
    const generation = this.generation;
    const session = this.session;
    if (!session) throw new ApiError(401);
    const send = async (s: Session) => {
      const result = await this.request('/api/v1' + path, method, body, s);
      if (this.generation !== generation) throw new ApiError(401);
      return result;
    };
    try {
      return await send(session);
    } catch (error) {
      if (!(error instanceof ApiError) || error.status !== 401) throw error;
      if (generation !== this.generation) throw error;
      if (this.session === session) {
        this.refreshing ??= this.rotate(session).finally(() => { if (generation === this.generation) this.refreshing = undefined; });
        await this.refreshing;
      }
      if (!this.session || generation !== this.generation) throw error;
      return send(this.session);
    }
  }

  async list<T>(path: string) {
    const rows: T[] = [];
    for (;;) {
      const page = await this.call<T[]>(path + '?limit=100&offset=' + rows.length);
      rows.push(...page);
      if (page.length < 100) return rows;
    }
  }
}
