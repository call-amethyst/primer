import { Injectable, signal } from '@angular/core';

interface Asset {
  displayName: string;
  displayIcon?: string;
  listViewIcon?: string;
  splash?: string;
}

export function artKey(value: string) {
  return value.toUpperCase().replace(/[^A-Z0-9]/g, '');
}

@Injectable({ providedIn: 'root' })
export class Artwork {
  private images = signal<Record<string, string>>({});
  private requested = new Set<string>();

  load(kind: 'maps' | 'agents') {
    if (this.requested.has(kind)) return;
    this.requested.add(kind);
    // Keep third-party requests separate from Primer's authenticated client.
    const path = kind === 'agents' ? 'agents?isPlayableCharacter=true' : 'maps';
    void fetch('https://valorant-api.com/v1/' + path, {
      credentials: 'omit', referrerPolicy: 'no-referrer',
    }).then(response => response.json()).then(({ data }: { data: Asset[] }) => {
      const entries: Record<string, string> = {};
      for (const asset of data) {
        const url = kind === 'agents' ? asset.displayIcon : asset.listViewIcon || asset.splash;
        if (url?.startsWith('https://media.valorant-api.com/')) {
          entries[artKey(asset.displayName)] = url;
        }
      }
      this.images.update(old => ({ ...old, ...entries }));
    }).catch(() => this.requested.delete(kind));
  }

  get(name: string) {
    return this.images()[artKey(name)];
  }
}
