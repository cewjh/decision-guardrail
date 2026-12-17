import type { DemoStatusResponse } from '../types';

interface DemoStatusStripProps {
  demoStatus: DemoStatusResponse | null;
}

/**
 * Compact status strip displaying hosted Cloudflare Workers AI model and approximate Neurons quota.
 * Renders nothing in self-hosted mode (when /v1/demo/status returns 404 or available: false).
 */
export function DemoStatusStrip({ demoStatus }: DemoStatusStripProps) {
  if (!demoStatus) {
    return null;
  }

  const quota = demoStatus.neurons_quota;

  return (
    <div
      data-testid="demo-status-strip"
      className="flex flex-wrap items-center gap-2 rounded border border-[#27272A] bg-[#111114] px-2.5 py-1.5 text-xs text-[#A1A1AA]"
    >
      <span className="inline-flex items-center gap-1.5">
        <span className="h-1.5 w-1.5 rounded-full bg-[#22C55E]" aria-hidden="true" />
        <span className="font-mono text-[#F4F4F5]">{demoStatus.default_model}</span>
      </span>

      {quota ? (
        <>
          <span className="text-[#27272A]" aria-hidden="true">
            |
          </span>
          <span className="font-mono">
            ~{quota.remaining_approx.toLocaleString()} / {quota.daily_limit.toLocaleString()} Neurons
          </span>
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
