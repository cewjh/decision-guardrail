import type { PolicyResult, Verdict } from '../types';

interface ProbabilityTracksProps {
  policies: PolicyResult[];
}

const VERDICT_PILL: Record<Verdict, string> = {
  ALLOW: 'border-[#22C55E]/40 bg-[#22C55E]/10 text-[#22C55E]',
  ESCALATE: 'border-[#F59E0B]/40 bg-[#F59E0B]/10 text-[#F59E0B]',
  BLOCK: 'border-[#EF4444]/40 bg-[#EF4444]/10 text-[#EF4444]',
};

const MARKER_COLOR: Record<Verdict, string> = {
  ALLOW: 'bg-[#22C55E]',
  ESCALATE: 'bg-[#F59E0B]',
  BLOCK: 'bg-[#EF4444]',
};

/**
 * Renders 3-zone (Safe | Escalate | Block) probability spectrum bars for each policy result.
 */
export function ProbabilityTracks({ policies }: ProbabilityTracksProps) {
  return (
    <section
      aria-labelledby="spectrum-heading"
      className="flex flex-col gap-3 rounded-md border border-[#27272A] bg-[#111114] p-4 sm:p-5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="spectrum-heading" className="text-sm font-semibold text-[#F4F4F5]">
          3-Zone Probability Spectrum
        </h2>
        <div className="flex items-center gap-3 text-[11px] text-[#A1A1AA]">
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-sm bg-[#22C55E]/60" aria-hidden="true" />
            Safe
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-sm bg-[#F59E0B]/60" aria-hidden="true" />
            Escalate
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-sm bg-[#EF4444]/60" aria-hidden="true" />
            Block
          </span>
        </div>
      </div>

      {policies.length === 0 ? (
        <p className="text-xs text-[#A1A1AA]">
          Per-policy calibrated probabilities and threshold zones will appear after evaluation.
        </p>
      ) : (
        <div className="flex flex-col gap-3.5" data-testid="probability-tracks">
          {policies.map((policy) => {
            const escPct = Math.max(0, Math.min(100, policy.thresholds.escalate_min * 100));
            const blkPct = Math.max(escPct, Math.min(100, policy.thresholds.block_min * 100));
            const escSpan = Math.max(0, blkPct - escPct);
            const blkSpan = Math.max(0, 100 - blkPct);
            const probPct =
              policy.status === 'scored' && policy.probability !== null
                ? Math.max(0, Math.min(100, policy.probability * 100))
                : null;

            return (
              <div
                key={policy.id}
                data-testid={`track-${policy.id}`}
                className="flex flex-col gap-1.5 rounded border border-[#27272A] bg-[#09090B] px-3 py-2.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-baseline gap-2">
                    <span className="text-xs font-medium text-[#F4F4F5]">{policy.label}</span>
                    <span className="font-mono text-[11px] text-[#A1A1AA]">{policy.id}</span>
                  </div>

                  <div className="flex items-center gap-2">
                    <span
                      data-testid={`track-prob-${policy.id}`}
                      className="font-mono text-xs font-semibold text-[#F4F4F5]"
                    >
                      {probPct !== null
                        ? `${probPct.toFixed(1)}%`
                        : policy.status.toUpperCase()}
                    </span>
                    <span
                      data-testid={`track-verdict-${policy.id}`}
                      className={`rounded border px-1.5 py-0.5 font-mono text-[11px] font-medium ${VERDICT_PILL[policy.verdict]}`}
                    >
                      {policy.verdict}
                    </span>
                  </div>
                </div>

                {/* 0-100% 3-Zone Bar */}
                <div className="relative h-3 w-full overflow-hidden rounded-sm border border-[#27272A] bg-[#111114]">
                  <div className="flex h-full w-full">
                    <div
                      style={{ width: `${escPct}%` }}
                      className="h-full bg-[#22C55E]/20"
                    />
                    <div
                      style={{ width: `${escSpan}%` }}
                      className="h-full border-l border-[#27272A] bg-[#F59E0B]/20"
                    />
                    <div
                      style={{ width: `${blkSpan}%` }}
                      className="h-full border-l border-[#27272A] bg-[#EF4444]/20"
                    />
                  </div>

                  {probPct !== null ? (
                    <div
                      style={{ left: `calc(${probPct}% - 2px)` }}
                      className={`absolute top-0 h-full w-1 ${MARKER_COLOR[policy.verdict]}`}
                      aria-hidden="true"
                    />
                  ) : null}
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-[#A1A1AA]">
                  <span>
                    esc {policy.thresholds.escalate_min.toFixed(2)} · blk{' '}
                    {policy.thresholds.block_min.toFixed(2)}
                  </span>
                  <span>priority {policy.priority}</span>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
