import { describe, expect, it } from 'vitest';
import type { GeminiStatus } from '../types';
import {
  formatCompactCount,
  formatGeminiQuotaSummary,
  resolveActiveHeaderProvider,
} from './demoStatus';

function makeGeminiStatus(usageToday: GeminiStatus['usage_today']): GeminiStatus {
  return {
    enabled: true,
    provider: 'gemini_decisions',
    model: 'gemini-decision-2',
    tier: 'free',
    limits: {
      rpm: 200,
      tpm: 50000,
      rpd: 10000,
    },
    usage_today: usageToday,
  };
}

describe('resolveActiveHeaderProvider', () => {
  it('defaults empty provider selection to cloudflare_clef', () => {
    expect(resolveActiveHeaderProvider('')).toBe('cloudflare_clef');
  });

  it('preserves explicit provider selections', () => {
    expect(resolveActiveHeaderProvider('gemini_decisions')).toBe('gemini_decisions');
    expect(resolveActiveHeaderProvider('openai_decisions')).toBe('openai_decisions');
  });
});

describe('formatCompactCount', () => {
  it('formats thousands compactly and preserves numbers below 1000', () => {
    expect(formatCompactCount(200)).toBe('200');
    expect(formatCompactCount(999)).toBe('999');
    expect(formatCompactCount(1500)).toBe('1.5K');
    expect(formatCompactCount(10000)).toBe('10K');
    expect(formatCompactCount(50000)).toBe('50K');
  });
});

describe('formatGeminiQuotaSummary', () => {
  it('formats remaining RPD with input tokens when usage_today has tokens', () => {
    const summary = formatGeminiQuotaSummary(
      makeGeminiStatus({
        daily_limit: 10000,
        requests_used_approx: 42,
        requests_remaining_approx: 9958,
        input_tokens_approx: 1234,
        approx: true,
        scope: 'global',
        cached_at: '2026-12-17T00:00:00Z',
      }),
    );

    expect(summary.label).toBe('~9,958 / 10,000 RPD · 1,234 tok');
    expect(summary.title).toBe(
      'Approximate daily requests remaining via AI Gateway (42 used today, resets midnight PT). Limits: 200 RPM · 50,000 TPM · 10,000 RPD.',
    );
  });

  it('omits token suffix when input_tokens_approx is 0', () => {
    const summary = formatGeminiQuotaSummary(
      makeGeminiStatus({
        daily_limit: 10000,
        requests_used_approx: 15,
        requests_remaining_approx: 9985,
        input_tokens_approx: 0,
        approx: true,
        scope: 'global',
        cached_at: '2026-12-17T00:00:00Z',
      }),
    );

    expect(summary.label).toBe('~9,985 / 10,000 RPD');
    expect(summary.title).toBe(
      'Approximate daily requests remaining via AI Gateway (15 used today, resets midnight PT). Limits: 200 RPM · 50,000 TPM · 10,000 RPD.',
    );
  });

  it('formats Free Tier limits and tooltip when usage_today is null', () => {
    const summary = formatGeminiQuotaSummary(makeGeminiStatus(null));

    expect(summary.label).toBe('Free: 10K RPD · 200 RPM · 50K TPM');
    expect(summary.title).toBe(
      'Gemini Decision 2 Free Tier limits (10,000 RPD, 200 RPM, 50,000 TPM; resets midnight PT).',
    );
  });
});
