import { Component, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { Api, ApiError } from '../../../api';
import { Card } from '../../../components/card/card';

@Component({
  imports: [Card, FormsModule],
  selector: 'app-login',
  styleUrl: './login.scss',
  templateUrl: './login.html',
})
export class Login {
  private api = inject(Api);
  private router = inject(Router);
  private route = inject(ActivatedRoute);
  register = signal(this.route.snapshot.queryParamMap.has('register'));
  busy = signal(false);
  error = signal('');
  created = signal(false);
  riot = '';
  password = '';
  confirmation = '';
  invitation = '';
  name = '';

  switchMode() {
    this.register.update(value => !value);
    this.error.set('');
    this.password = this.confirmation = this.invitation = '';
    this.created.set(false);
  }

  async submit() {
    if (this.busy()) return;
    this.error.set('');
    if (this.register() && this.confirmation !== this.password) {
      this.error.set('Die Passwörter stimmen nicht überein.');
      return;
    }
    this.busy.set(true);
    try {
      if (this.register()) {
        await this.api.register({
          name: this.name.trim(), riot_name: this.riot.trim(),
          invitation: this.invitation.trim(), password: this.password,
        });
        this.register.set(false);
        this.created.set(true);
        this.invitation = this.confirmation = '';
      }
      await this.api.login(this.riot.trim(), this.password);
      this.password = '';
      const next = this.route.snapshot.queryParamMap.get('next') ?? '';
      const allowed = ['/history', '/team', '/rankings', '/matches', '/schedule', '/compositions'].includes(next) ||
        /^\/(?:schedule|compositions)\?event=[a-f0-9-]{36}$/i.test(next);
      await this.router.navigateByUrl(allowed ? next : '/matches');
    } catch (e) {
      const status = e instanceof ApiError ? e.status : 0;
      this.error.set(status === 401 ? 'Riot-ID oder Passwort stimmt nicht.' :
        status === 403 ? 'Die Einladung ist ungültig oder abgelaufen.' :
        status === 409 ? 'Diese Riot-ID ist bereits vergeben.' : new ApiError(status).message);
    } finally {
      this.busy.set(false);
    }
  }
}
