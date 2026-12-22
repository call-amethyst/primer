import { RouterLink } from '@angular/router';
import { Component } from '@angular/core';
import { Card } from '../../components/card/card';
import { NgIcon, provideIcons } from '@ng-icons/core';
import { gameCalendar, gamePodium } from '@ng-icons/game-icons';
import { gameTeamUpgrade } from '@ng-icons/game-icons';
import { gameArcheryTarget } from '@ng-icons/game-icons';

@Component({
  imports: [Card, NgIcon, RouterLink],
  providers: [provideIcons({ gameCalendar, gamePodium, gameTeamUpgrade, gameArcheryTarget })],
  selector: 'app-homepage',
  styleUrl: './homepage.scss',
  templateUrl: './homepage.html',
  host: {
    class: 'home-page',
  },
})
export class Homepage {}
