import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import { UptimeHistoryCard } from './MonitorDetail.jsx';

// Regression guard for #131: the card read `day` while the API sends `date`,
// so both axis labels rendered as "undefined". Rows are shaped exactly like
// GET /v1/monitors/{id}/uptime-history (UptimeHistoryPoint).
describe('UptimeHistoryCard', () => {
  it('labels the axis from the API rows', () => {
    const data = [
      { date: '2026-11-01', up_count: 10, sample_count: 10, uptime_pct: 100 },
      { date: '2026-11-28', up_count: 9, sample_count: 10, uptime_pct: 90 },
    ];
    const { container } = render(
      <UptimeHistoryCard data={data} loading={false} range="30d" onRangeChange={() => {}} />,
    );
    expect(container.textContent).not.toContain('undefined');
    expect(container.textContent).toMatch(/Nov 1\b/);
    expect(container.textContent).toMatch(/Nov 28\b/);
  });
});
