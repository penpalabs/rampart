// Capture the docs screenshots (07–21 + the README hero shots) from a running
// Rampart that already has real data — normally the examples/everything stack
// after it has run for ~30 minutes. The first-run shots (01–06) come from
// e2e/screenshots.spec.js, which needs an empty database, and so does
// 15-service-map.png (the everything demo app is a single traced service) and
// 09-notifications.png (its channels are placeholders named "needs real creds").
//
//   RAMPART_URL=http://localhost:3000 RAMPART_EMAIL=… RAMPART_PASSWORD=… \
//     npm run screenshots:live
import { chromium } from 'playwright';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const BASE = process.env.RAMPART_URL || 'http://localhost:3000';
const EMAIL = process.env.RAMPART_EMAIL || 'demo@rampart.local';
const PASSWORD = process.env.RAMPART_PASSWORD;
if (!PASSWORD) throw new Error('set RAMPART_PASSWORD');

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const SHOTS = path.join(ROOT, 'docs/assets/screenshots');
const shot = (name) => path.join(SHOTS, name);

const browser = await chromium.launch();
const ctx = await browser.newContext({
  baseURL: BASE,
  viewport: { width: 1440, height: 900 },
  deviceScaleFactor: 2,
});
const login = await ctx.request.post('/v1/auth/login', { data: { email: EMAIL, password: PASSWORD } });
if (!login.ok()) throw new Error(`login failed: ${login.status()}`);
const api = async (p) => (await ctx.request.get(p)).json();
const items = (r) => (Array.isArray(r) ? r : r.items || []);

const page = await ctx.newPage();
async function capture(hash, files, { settle = 2500, before } = {}) {
  await page.goto('about:blank'); // force a full load: views read their id on mount
  await page.goto('/' + hash, { waitUntil: 'load' });
  if (before) await before();
  await page.waitForTimeout(settle);
  for (const f of [].concat(files)) await page.screenshot({ path: f });
  console.log('✓', [].concat(files).map((f) => path.basename(f)).join(', '));
}

// Most interesting monitor: an HTTP check that is up.
const monitors = items(await api('/v1/monitors'));
const mon = monitors.find((m) => m.kind === 'http' && m.current_status === 'up') || monitors[0];
// Richest trace from the demo app (not Rampart's own self-traces).
const traces = items(await api('/v1/traces?limit=200'))
  .filter((t) => t.root_service !== 'rampart')
  .sort((a, b) => b.span_count - a.span_count);

await capture(`#/monitor/${mon.id}`, shot('07-monitor-detail.png'));
await capture('', [shot('08-dashboard-populated.png'), path.join(ROOT, 'docs/assets/dashboard.png')]);
await capture('#/status-page', shot('10-status-pages.png'));
await capture('#/errors', shot('12-errors.png'), {
  before: () => page.getByRole('button', { name: /^open$/i }).first().click({ timeout: 4000 }).catch(() => {}),
});
// Hide Rampart's own self-traces so the demo app's requests fill the list.
await capture('#/traces', shot('13-traces.png'), {
  before: async () => {
    await page.getByPlaceholder(/^service/i).fill('demo-backend');
    await page.getByRole('button', { name: /^apply$/i }).click();
  },
});
if (traces[0]) await capture(`#/traces/${traces[0].trace_id}`, shot('14-trace-waterfall.png'));
await capture('#/logs', shot('16-logs.png'));
await capture('#/rum', shot('17-rum.png'));
await capture('#/on-call', shot('18-on-call.png'));
await capture('#/alert-rules', shot('19-alert-rules.png'));
await capture('#/settings/ingest', shot('20-ingest-token.png'));
await capture('#/new-monitor', shot('21-synthetics.png'), {
  before: async () => {
    await page.getByText('Synthetic transaction', { exact: true }).click({ timeout: 4000 });
    await page.getByRole('button', { name: /continue/i }).click({ timeout: 4000 }).catch(() => {});
  },
});

// Dark theme last: the app persists it in localStorage.
await page.evaluate(() => localStorage.setItem('rampart_theme', 'dark'));
await capture('', [shot('11-dashboard-dark.png'), path.join(ROOT, 'docs/assets/dashboard-dark.png')]);

await browser.close();
