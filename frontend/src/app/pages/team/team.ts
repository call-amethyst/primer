import { Component, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Api, ApiError } from '../../api';

interface Member {
  id: string;
  name: string;
  riot_name: string;
  roles: string[];
  enabled: boolean;
}

@Component({
  selector: 'app-team',
  imports: [FormsModule],
  templateUrl: './team.html',
})
export class TeamPage {
  private api = inject(Api);
  roles = ['player', 'substitute', 'captain', 'coach', 'analyst', 'manager', 'admin'];
  members = signal<Member[]>([]);
  invitation = signal('');
  selected = ['player'];
  busy = signal(false);
  message = signal('');
  target = signal('');

  constructor() {
    void this.run('load', async () => this.members.set(await this.api.call<Member[]>('/users')));
  }

  toggle(values: string[], role: string) {
    if (values.includes(role)) values.splice(values.indexOf(role), 1);
    else values.push(role);
  }

  async run(target: string, task: () => Promise<void>) {
    this.target.set(target);
    this.message.set('');
    this.busy.set(true);
    try {
      await task();
    } catch (e) {
      this.message.set(e instanceof ApiError && e.status === 409
        ? 'Mindestens ein aktiver Admin muss bleiben.' : (e as Error).message);
    } finally { this.busy.set(false); }
  }

  invite() {
    this.invitation.set('');
    return this.run('invite', async () => {
      this.invitation.set(await this.api.call<string>('/invitations', 'POST', { roles: this.selected }));
    });
  }

  save(member: Member) {
    if (!confirm('Zugriff ändern? Offene Einladungen dieses Mitglieds werden ungültig.')) return;
    return this.run(member.id, async () => {
      const { enabled, roles } = member;
      await this.api.command('/users/' + member.id + '/access', 'PUT', { enabled, roles });
      if (member.id === this.api.team()?.id) this.api.logout();
      else this.message.set('Zugriff gespeichert.');
    });
  }
}
