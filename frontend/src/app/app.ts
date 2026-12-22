import { Api } from './api';
import { DOCUMENT } from '@angular/common';
import { Component, inject, signal } from '@angular/core';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';

@Component({
  selector: 'app-root',
  imports: [RouterLink, RouterLinkActive, RouterOutlet],

  templateUrl: './app.html',
  styleUrl: './app.scss',
  host: {
    class: 'app-shell',
  },
})
export class App {
  private readonly document = inject(DOCUMENT);
  readonly isDarkMode = signal(this.getPreferredTheme());
  readonly api = inject(Api);

  constructor() {
    this.applyTheme();
  }

  toggleTheme() {
    this.isDarkMode.update((isDark) => !isDark);
    this.applyTheme();
  }

  private getPreferredTheme() {
    const window = this.document.defaultView;
    if (!window) {
      return false;
    }

    try {
      const savedTheme = window.localStorage.getItem('primer-theme');
      return savedTheme ? savedTheme === 'dark' : window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false;
    } catch (error) {
      console.warn('Could not read the saved theme preference.', error);
      return window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false;
    }
  }

  private applyTheme() {
    const theme = this.isDarkMode() ? 'dark' : 'light';
    this.document.documentElement.setAttribute('data-theme', theme);

    try {
      this.document.defaultView?.localStorage.setItem('primer-theme', theme);
    } catch (error) {
      console.warn('Could not save the theme preference.', error);
    }
  }
}
