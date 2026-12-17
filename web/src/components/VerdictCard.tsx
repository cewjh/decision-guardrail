import { CheckCircle, Prohibit, Warning } from '@phosphor-icons/react';
import type { EvaluationResponse, Verdict } from '../types';

interface VerdictCardProps {
  response: EvaluationResponse | null;
  isWhatIfModified: boolean;
  isEvaluating: boolean;
}

const VERDICT_STYLES: Record<
  Verdict,
  {
    badgeClass: string;
    label: string;
    summary: string;
  }
> = {
  ALLOW: {
    badgeClass: 'border-[#22C55E]/40 bg-[#22C55E]/10 text-[#22C55E]',
    label: 'ALLOW',
    summary: 'All active policies scored below escalation thresholds.',
  },
  ESCALATE: {
    badgeClass: 'border-[#F59E0B]/40 bg-[#F59E0B]/10 text-[#F59E0B]',
    label: 'ESCALATE',
    summary: 'Gray-zone score or policy deferral requires secondary review.',
  },
  BLOCK: {
    badgeClass: 'border-[#EF4444]/40 bg-[#EF4444]/10 text-[#EF4444]',
    label: 'BLOCK',
    summary: 'High-confidence policy trigger or fail-closed block action.',
  },
};

function VerdictIcon({ verdict }: { verdict: Verdict }) {
  switch (verdict) {
    case 'ALLOW':
      return <CheckCircle size={20} weight="regular" aria-hidden="true" />;
    case 'ESCALATE':
      return <Warning size={20} weight="regular" aria-hidden="true" />;
    case 'BLOCK':
      return <Prohibit size={20} weight="regular" aria-hidden="true" />;
  }
}

/**
 * Displays the resolved evaluation verdict, winning policy, and split local/upstream latency.
 */
export function VerdictCard({
  response,
  isWhatIfModified,
  isEvaluating,
}: VerdictCardProps) {
  if (!response) {
    return (
      <section
        aria-labelledby="verdict-heading"
        className="rounded-md border border-[#27272A] bg-[#111114] p-4 sm:p-5"
      >
        <h2 id="verdict-heading" className="text-sm font-semibold text-[#F4F4F5]">
          Evaluation Verdict
        </h2>
        <p className="mt-2 text-sm text-[#A1A1AA]">
          {isEvaluating
            ? 'Scoring input across active predicates...'
            : 'Select a preset chip or press Evaluate to inspect the calibrated decision and 3-zone probability spectrum.'}
        </p>
      </section>
    );
  }

  const style = VERDICT_STYLES[response.verdict];
  const { meta } = response;

  return (
    <section
      aria-labelledby="verdict-heading"
      aria-live="polite"
      className="flex flex-col gap-4 rounded-md border border-[#27272A] bg-[#111114] p-4 sm:p-5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 id="verdict-heading" className="text-sm font-semibold text-[#F4F4F5]">
            Evaluation Verdict
          </h2>
          {isWhatIfModified ? (
            <span
              data-testid="whatif-badge"
              className="rounded border border-[#F59E0B]/40 bg-[#F59E0B]/10 px-2 py-0.5 text-[11px] font-medium text-[#F59E0B]"
            >
              What-If Preview
            </span>
          ) : null}
        </div>

        <div className="font-mono text-xs text-[#A1A1AA]" data-testid="latency-split">
          {meta.local_ms}ms + {meta.upstream_ms}ms ={' '}
          <span className="text-[#F4F4F5]">{meta.total_ms}ms</span>
        </div>
      </div>

      {/* Hero Verdict + Winning Policy */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded border border-[#27272A] bg-[#18181B] px-3.5 py-3">
        <div className="flex items-center gap-3">
          <span
            data-testid="verdict-badge"
            className={`inline-flex items-center gap-1.5 rounded border px-3 py-1 font-mono text-sm font-semibold ${style.badgeClass}`}
          >
            <VerdictIcon verdict={response.verdict} />
            <span>{style.label}</span>
          </span>
          <span className="text-xs text-[#A1A1AA]">{style.summary}</span>
        </div>

        <div className="flex items-center gap-1.5 text-xs">
          <span className="text-[#A1A1AA]">Winning policy:</span>
          <span
            data-testid="winning-policy"
            className="rounded border border-[#27272A] bg-[#09090B] px-2 py-0.5 font-mono text-[#F4F4F5]"
          >
            {response.winning_policy ?? 'none'}
          </span>
        </div>
      </div>

      {/* Operational Metadata Grid */}
      <dl className="grid grid-cols-2 gap-x-4 gap-y-2 border-t border-[#27272A] pt-3 text-xs sm:grid-cols-4">
        <div>
          <dt className="text-[#A1A1AA]">Provider</dt>
          <dd className="mt-0.5 truncate font-mono text-[#F4F4F5]" data-testid="meta-provider">
            {meta.provider}
          </dd>
        </div>
        <div>
          <dt className="text-[#A1A1AA]">Model</dt>
          <dd className="mt-0.5 truncate font-mono text-[#F4F4F5]" title={meta.model}>
            {meta.model}
          </dd>
        </div>
        <div>
          <dt className="text-[#A1A1AA]">Input tokens</dt>
          <dd className="mt-0.5 font-mono text-[#F4F4F5]">
            {meta.input_tokens !== null ? meta.input_tokens : '—'}
          </dd>
        </div>
        <div>
          <dt className="text-[#A1A1AA]">Cache / Auth</dt>
          <dd className="mt-0.5 font-mono text-[#F4F4F5]" data-testid="meta-auth">
            {meta.cached ? 'cached' : 'fresh'} · {meta.byok ? 'BYOK' : 'default'}
          </dd>
        </div>
      </dl>
    </section>
  );
}
