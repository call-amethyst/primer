import { inject } from '@angular/core';
import { Router, Routes } from '@angular/router';
import { Api } from './api';
import { Homepage } from './pages/homepage/homepage';
import { Login } from './pages/auth/login/login';


export const routes: Routes = [
  { path: 'login', component: Login, canActivate: [() => !inject(Api).team() || inject(Router).parseUrl('/home')] },
  { path: 'home', component: Homepage },
  { path: '**', redirectTo: 'home' },
];
