// Guards the locale dictionaries against repeated keys. A repeated key in an
// object literal is legal JavaScript: the later entry silently wins, so the
// build never complains and a stale translation can hide behind a newer one.
// The check reads the source text because the loaded object has already
// dropped the duplicates.

import { describe, it, expect } from 'vitest';

// Raw source of every locale file, keyed by path.
const SOURCES = import.meta.glob('./i18n/*.js', { query: '?raw', import: 'default', eager: true });
const KEY = /^\s*'([^']+)'\s*:/;

describe('locale dictionaries', () => {
  it('finds every locale file', () => {
    expect(Object.keys(SOURCES).length).toBeGreaterThanOrEqual(6);
  });

  it.each(Object.entries(SOURCES))('%s has no repeated keys', (_path, src) => {
    const seen = new Set();
    const repeated = [];
    for (const line of src.split('\n')) {
      const key = line.match(KEY)?.[1];
      if (!key) continue;
      if (seen.has(key)) repeated.push(key);
      seen.add(key);
    }
    expect(repeated).toEqual([]);
  });
});
