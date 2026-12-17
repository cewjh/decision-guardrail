import type { GeminiStatus, ProviderKind } from '../types';

/**
 * Resolves the active provider shown in the top-right header switcher.
 * Empty override defaults to the hosted default provider ('cloudflare_clef').
 */
export function resolveActiveHeaderProvider(selectedProvider: ProviderKind | ''): ProviderKind {
  return selectedProvider === '' ? 'cloudflare_clef' : selectedProvider;
}

/**
 * Formats compact counts for rate-limit badges (e.g. 10000 -> "10K", 1500 -> "1.5K").
 */
export function formatCompactCount(n: number): string {
  if (n < 1000) {
    return String(n);
  }
  const k = n / 1000;
  return `${Number.isInteger(k) ? k : Number(k.toFixed(1))}K`;
}

/**
 * Formats the Gemini Free Tier quota or rate-limit summary and tooltip for DemoStatusStrip.
 */
export function formatGeminiQuotaSummary(gemini: GeminiStatus): {
  label: string;
  title: string;
} {
  if (gemini.usage_today) {
    const tokenSuffix =
      gemini.usage_today.input_tokens_approx > 0
        ? ` · ${gemini.usage_today.input_tokens_approx.toLocaleString('en-US')} tok`
        : '';
    const label = `~${gemini.usage_today.requests_remaining_approx.toLocaleString('en-US')} / ${gemini.usage_today.daily_limit.toLocaleString('en-US')} RPD${tokenSuffix}`;
    const title = `Approximate daily requests remaining via AI Gateway (${gemini.usage_today.requests_used_approx.toLocaleString('en-US')} used today, resets midnight PT). Limits: ${gemini.limits.rpm} RPM · ${gemini.limits.tpm.toLocaleString('en-US')} TPM · ${gemini.limits.rpd.toLocaleString('en-US')} RPD.`;
    return { label, title };
  }

  const label = `Free: ${formatCompactCount(gemini.limits.rpd)} RPD · ${gemini.limits.rpm} RPM · ${formatCompactCount(gemini.limits.tpm)} TPM`;
  const title = `Gemini Decision 2 Free Tier limits (${gemini.limits.rpd.toLocaleString('en-US')} RPD, ${gemini.limits.rpm} RPM, ${gemini.limits.tpm.toLocaleString('en-US')} TPM; resets midnight PT).`;
  return { label, title };
}
