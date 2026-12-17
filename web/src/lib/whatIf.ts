import type {
  EvaluationResponse,
  PolicyResult,
  PolicyThresholds,
  Verdict,
} from '../types';

/** Numeric severity rank matching guardrail-core: BLOCK (2) > ESCALATE (1) > ALLOW (0). */
export function verdictRank(verdict: Verdict): number {
  switch (verdict) {
    case 'BLOCK':
      return 2;
    case 'ESCALATE':
      return 1;
    case 'ALLOW':
      return 0;
  }
}

/**
 * Classifies a calibrated probability against 3-zone policy thresholds.
 * Non-finite or out-of-range values fail closed to BLOCK.
 */
export function classifyProbability(
  probability: number,
  thresholds: PolicyThresholds,
): Verdict {
  if (!Number.isFinite(probability) || probability < 0 || probability > 1) {
    return 'BLOCK';
  }
  if (probability >= thresholds.block_min) {
    return 'BLOCK';
  }
  if (probability >= thresholds.escalate_min) {
    return 'ESCALATE';
  }
  return 'ALLOW';
}

function comparePolicyPriority(a: PolicyResult, b: PolicyResult): number {
  const rankDiff = verdictRank(a.verdict) - verdictRank(b.verdict);
  if (rankDiff !== 0) {
    return rankDiff;
  }

  const priorityDiff = a.priority - b.priority;
  if (priorityDiff !== 0) {
    return priorityDiff;
  }

  const probA = a.probability ?? 0;
  const probB = b.probability ?? 0;
  if (probA !== probB) {
    return probA - probB;
  }

  // Smaller policy_id wins on complete ties, so reverse order for max selection.
  if (a.id < b.id) return 1;
  if (a.id > b.id) return -1;
  return 0;
}

/**
 * Deterministically resolves the winning verdict and policy ID using:
 * (verdict_rank DESC, priority DESC, calibrated_probability DESC, policy_id ASC).
 */
export function resolveWinningPolicy(results: PolicyResult[]): {
  verdict: Verdict;
  winning_policy: string | null;
} {
  if (results.length === 0) {
    return { verdict: 'ALLOW', winning_policy: null };
  }

  let winner = results[0];
  for (let i = 1; i < results.length; i += 1) {
    if (comparePolicyPriority(results[i], winner) > 0) {
      winner = results[i];
    }
  }

  if (winner.verdict === 'ALLOW') {
    return { verdict: 'ALLOW', winning_policy: null };
  }

  return { verdict: winner.verdict, winning_policy: winner.id };
}

export interface WhatIfSimulation {
  response: EvaluationResponse;
  isModified: boolean;
}

/**
 * Re-evaluates a server response locally using modified What-If thresholds
 * with zero network calls. Preserves fail-closed verdicts for refused/error policies.
 */
export function simulateWhatIf(
  response: EvaluationResponse,
  overrides: Record<string, PolicyThresholds>,
): WhatIfSimulation {
  let isModified = false;

  const nextPolicies: PolicyResult[] = response.policies.map((policy) => {
    const override = overrides[policy.id];
    if (!override) {
      return policy;
    }

    const changed =
      Math.abs(override.escalate_min - policy.thresholds.escalate_min) > 1e-6 ||
      Math.abs(override.block_min - policy.thresholds.block_min) > 1e-6;

    if (changed) {
      isModified = true;
    }

    // Fail-closed invariant: refused/error policies must never coerce to ALLOW.
    if (policy.status !== 'scored' || policy.probability === null) {
      return {
        ...policy,
        thresholds: { ...override },
        verdict: policy.verdict === 'ALLOW' ? 'ESCALATE' : policy.verdict,
      };
    }

    const nextVerdict = classifyProbability(policy.probability, override);
    return {
      ...policy,
      thresholds: { ...override },
      verdict: nextVerdict,
    };
  });

  const { verdict, winning_policy } = resolveWinningPolicy(nextPolicies);

  return {
    response: {
      ...response,
      verdict,
      winning_policy,
      policies: nextPolicies,
    },
    isModified,
  };
}
