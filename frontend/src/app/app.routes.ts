import { inject } from '@angular/core';
import { CanActivateFn, Router, Routes } from '@angular/router';
import { Api } from './api';
import { Homepage } from './pages/homepage/homepage';
import { Login } from './pages/auth/login/login';

const signedIn: CanActivateFn = (_, state) => inject(Api).team() !== null ||
  inject(Router).createUrlTree(['/login'], { queryParams: { next: state.url } });
const admin: CanActivateFn = () => inject(Api).team()?.admin || inject(Router).parseUrl('/home');

export const routes: Routes = [
  { path: 'login', component: Login, canActivate: [() => !inject(Api).team() || inject(Router).parseUrl('/matches')] },
  { path: 'home', component: Homepage },
  { path: 'schedule', canActivate: [signedIn], loadComponent: () => import('./pages/schedule/schedule').then(m => m.Schedule) },
  { path: 'matches', canActivate: [signedIn], loadComponent: () => import('./pages/matches/matches').then(m => m.Matches) },
  { path: "history", canActivate: [signedIn], loadComponent: () => import("./pages/history/history").then(m => m.HistoryPage) },
  { path: 'compositions', canActivate: [signedIn], loadComponent: () => import('./pages/team-comp/team-comp').then(m => m.TeamComp) },
  { path: 'rankings', canActivate: [signedIn], loadComponent: () => import('./pages/rankings/rankings').then(m => m.Rankings) },
  { path: 'team', canActivate: [signedIn, admin], loadComponent: () => import('./pages/team/team').then(m => m.TeamPage) },
  { path: '**', redirectTo: 'home' },
];
