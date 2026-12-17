import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { Info } from '@phosphor-icons/react';
import {
  formatGeminiQuotaSummary,
  resolveActiveHeaderProvider,
} from '../lib/demoStatus';
import type { DemoStatusResponse, ProviderKind } from '../types';

const MODEL_VARIANCE_TOOLTIP = 'Accuracy, scores, and latency vary by model.';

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
  const tooltipId = useId();
  const tooltipContainerRef = useRef<HTMLSpanElement | null>(null);
  const [isHovered, setIsHovered] = useState(false);
  const [isFocused, setIsFocused] = useState(false);
  const [isPinned, setIsPinned] = useState(false);
  const isTooltipOpen = isHovered || isFocused || isPinned;

  useEffect(() => {
    if (!isTooltipOpen) {
      return;
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setIsHovered(false);
        setIsFocused(false);
        setIsPinned(false);
      }
    };

    const handlePointerDown = (event: PointerEvent) => {
      if (
        tooltipContainerRef.current &&
        !tooltipContainerRef.current.contains(event.target as Node)
      ) {
        setIsHovered(false);
        setIsFocused(false);
        setIsPinned(false);
      }
    };

    document.addEventListener('keydown', handleKeyDown);
    document.addEventListener('pointerdown', handlePointerDown);

    return () => {
      document.removeEventListener('keydown', handleKeyDown);
      document.removeEventListener('pointerdown', handlePointerDown);
    };
  }, [isTooltipOpen]);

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
          <>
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
            <span
              ref={tooltipContainerRef}
              className="relative inline-flex items-center"
              onMouseEnter={() => setIsHovered(true)}
              onMouseLeave={() => setIsHovered(false)}
            >
              <button
                type="button"
                data-testid="model-variance-info-btn"
                aria-label="Model performance note"
                aria-describedby={isTooltipOpen ? tooltipId : undefined}
                aria-expanded={isTooltipOpen}
                onFocus={() => setIsFocused(true)}
                onBlur={() => setIsFocused(false)}
                onClick={() => setIsPinned((prev) => !prev)}
                className="inline-flex h-5 w-5 items-center justify-center rounded text-[#A1A1AA] transition-colors hover:text-[#F4F4F5]"
              >
                <Info size={14} weight="regular" aria-hidden="true" />
              </button>
              {isTooltipOpen ? (
                <span
                  id={tooltipId}
                  role="tooltip"
                  data-testid="model-variance-tooltip"
                  className="absolute right-0 top-full z-20 mt-1.5 w-52 rounded border border-[#27272A] bg-[#18181B] px-2.5 py-1.5 text-[11px] leading-snug text-[#F4F4F5] sm:left-0 sm:right-auto"
                >
                  {MODEL_VARIANCE_TOOLTIP}
                </span>
              ) : null}
            </span>
          </>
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
