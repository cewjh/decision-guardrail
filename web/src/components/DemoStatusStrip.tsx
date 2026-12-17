import type { ReactNode } from 'react';
import {
  formatGeminiQuotaSummary,
  resolveActiveHeaderProvider,
} from '../lib/demoStatus';
import type { DemoStatusResponse, ProviderKind } from '../types';

interface DemoStatusStripProps {
  demoStatus: DemoStatusResponse | null;
  selectedProvider: ProviderKind | '';
  onProviderChange: (next: ProviderKind | '') => void;
}

/**
 * Compact status strip displaying hosted provider switcher, quota/rate-limit summary,
 * and fixed-window rate limits.
 * Renders nothing in self-hosted mode (when /v1/demo/status returns 404 or available: false).
 */
export function DemoStatusStrip({
  demoStatus,
  selectedProvider,
  onProviderChange,
}: DemoStatusStripProps) {
  if (!demoStatus) {
    return null;
  }

  const activeProvider = resolveActiveHeaderProvider(selectedProvider);
  const gemini = demoStatus.gemini_status;
  const quota = demoStatus.neurons_quota;
  const isCustomProvider =
    activeProvider !== 'cloudflare_clef' && activeProvider !== 'gemini_decisions';

  let middleSegment: ReactNode = null;
  if (activeProvider === 'cloudflare_clef') {
    if (quota) {
      middleSegment = (
        <span className="font-mono">
          ~{quota.remaining_approx.toLocaleString('en-US')} /{' '}
          {quota.daily_limit.toLocaleString('en-US')} Neurons
        </span>
      );
    }
  } else if (activeProvider === 'gemini_decisions' && gemini?.enabled) {
    const { label, title } = formatGeminiQuotaSummary(gemini);
    middleSegment = (
      <span data-testid="gemini-status-quota" className="font-mono" title={title}>
        {label}
      </span>
    );
  } else {
    middleSegment = (
      <span data-testid="byok-status-badge" className="font-mono">
        BYOK
      </span>
    );
  }

  const staticProviderLabel =
    activeProvider === 'cloudflare_clef' ? demoStatus.default_model : activeProvider;

  return (
    <div
      data-testid="demo-status-strip"
      className="flex flex-wrap items-center gap-2 rounded border border-[#27272A] bg-[#111114] px-2.5 py-1.5 text-xs text-[#A1A1AA]"
    >
      <span className="inline-flex items-center gap-1.5">
        <span className="h-1.5 w-1.5 rounded-full bg-[#22C55E]" aria-hidden="true" />
        {gemini?.enabled ? (
          <select
            data-testid="header-provider-select"
            aria-label="Decisions API provider"
            value={activeProvider}
            onChange={(e) => onProviderChange(e.target.value as ProviderKind)}
            className="cursor-pointer rounded border border-[#27272A] bg-[#09090B] px-1.5 py-0.5 font-mono text-xs text-[#F4F4F5] hover:border-[#3F3F46]"
          >
            <option value="cloudflare_clef">{demoStatus.default_model}</option>
            <option value="gemini_decisions">{gemini.model}</option>
            {isCustomProvider ? (
              <option value={activeProvider}>{activeProvider}</option>
            ) : null}
          </select>
        ) : (
          <span className="font-mono text-[#F4F4F5]">{staticProviderLabel}</span>
        )}
      </span>

      {middleSegment ? (
        <>
          <span className="text-[#27272A]" aria-hidden="true">
            |
          </span>
          {middleSegment}
        </>
      ) : null}

      <span className="text-[#27272A]" aria-hidden="true">
        |
      </span>
      <span className="font-mono">
        {demoStatus.rate_limit.max_requests} req/{demoStatus.rate_limit.window_seconds}s
      </span>
    </div>
  );
}
