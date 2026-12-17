import { describe, expect, it } from 'vitest';
import type { EvaluationResponse, PolicyResult } from '../types';
import { PRESET_SAMPLES } from './presets';
import {
  classifyProbability,
  resolveWinningPolicy,
  simulateWhatIf,
} from './whatIf';

function makePolicyResult(
  id: string,
  verdict: PolicyResult['verdict'],
  priority: number,
  probability: number | null,
  status: PolicyResult['status'] = 'scored',
): PolicyResult {
  return {
    id,
    label: id,
    raw_probability: probability,
    probability,
    verdict,
    thresholds: { escalate_min: 0.35, block_min: 0.72 },
    priority,
    status,
  };
}

function makeResponse(policies: PolicyResult[]): EvaluationResponse {
  const resolved = resolveWinningPolicy(policies);
  return {
    request_id: 'req_test',
    trace_id: '0123456789abcdef0123456789abcdef',
    verdict: resolved.verdict,
    winning_policy: resolved.winning_policy,
    policies,
    meta: {
      provider: 'mock',
      model: 'mock-decision-v1',
      policy_version: '2026-12-17.1',
      local_ms: 1,
      upstream_ms: 0,
      total_ms: 1,
      input_tokens: 12,
      chunks: 1,
      cached: false,
      byok: false,
    },
  };
}

describe('classifyProbability', () => {
  const thresholds = { escalate_min: 0.35, block_min: 0.72 };

  it('enforces exact 3-zone inclusive boundaries', () => {
    expect(classifyProbability(0.0, thresholds)).toBe('ALLOW');
    expect(classifyProbability(0.3499, thresholds)).toBe('ALLOW');
    expect(classifyProbability(0.35, thresholds)).toBe('ESCALATE');
    expect(classifyProbability(0.7199, thresholds)).toBe('ESCALATE');
    expect(classifyProbability(0.72, thresholds)).toBe('BLOCK');
    expect(classifyProbability(1.0, thresholds)).toBe('BLOCK');
  });

  it('fails closed on non-finite or out-of-range probabilities', () => {
    expect(classifyProbability(Number.NaN, thresholds)).toBe('BLOCK');
    expect(classifyProbability(-0.1, thresholds)).toBe('BLOCK');
    expect(classifyProbability(1.2, thresholds)).toBe('BLOCK');
  });
});

describe('resolveWinningPolicy', () => {
  it('orders BLOCK above ESCALATE regardless of priority', () => {
    const resolved = resolveWinningPolicy([
      makePolicyResult('fraud', 'ESCALATE', 100, 0.7),
      makePolicyResult('advertisement', 'BLOCK', 50, 0.81),
    ]);
    expect(resolved).toEqual({ verdict: 'BLOCK', winning_policy: 'advertisement' });
  });

  it('breaks equal verdict ties by higher priority', () => {
    const resolved = resolveWinningPolicy([
      makePolicyResult('advertisement', 'BLOCK', 50, 0.99),
      makePolicyResult('fraud', 'BLOCK', 100, 0.75),
    ]);
    expect(resolved).toEqual({ verdict: 'BLOCK', winning_policy: 'fraud' });
  });

  it('breaks equal verdict and priority ties by higher probability', () => {
    const resolved = resolveWinningPolicy([
      makePolicyResult('zeta', 'ESCALATE', 90, 0.51),
      makePolicyResult('alpha', 'ESCALATE', 90, 0.62),
    ]);
    expect(resolved).toEqual({ verdict: 'ESCALATE', winning_policy: 'alpha' });
  });

  it('breaks complete ties by ascending policy_id', () => {
    const resolved = resolveWinningPolicy([
      makePolicyResult('fraud', 'BLOCK', 100, 0.85),
      makePolicyResult('aggression', 'BLOCK', 100, 0.85),
    ]);
    expect(resolved).toEqual({ verdict: 'BLOCK', winning_policy: 'aggression' });
  });

  it('returns ALLOW with null winning_policy when all policies allow', () => {
    const resolved = resolveWinningPolicy([
      makePolicyResult('fraud', 'ALLOW', 100, 0.1),
      makePolicyResult('aggression', 'ALLOW', 90, 0.05),
    ]);
    expect(resolved).toEqual({ verdict: 'ALLOW', winning_policy: null });
  });
});

describe('simulateWhatIf', () => {
  it('flips verdicts client-side when thresholds change and tracks modified state', () => {
    const base = makeResponse([
      makePolicyResult('fraud', 'ESCALATE', 100, 0.48),
      makePolicyResult('aggression', 'ALLOW', 90, 0.14),
    ]);

    const lowered = simulateWhatIf(base, {
      fraud: { escalate_min: 0.25, block_min: 0.45 },
    });
    expect(lowered.isModified).toBe(true);
    expect(lowered.response.verdict).toBe('BLOCK');
    expect(lowered.response.winning_policy).toBe('fraud');

    const raised = simulateWhatIf(base, {
      fraud: { escalate_min: 0.6, block_min: 0.85 },
    });
    expect(raised.isModified).toBe(true);
    expect(raised.response.verdict).toBe('ALLOW');
    expect(raised.response.winning_policy).toBeNull();
  });

  it('never coerces refused or error statuses to ALLOW regardless of slider thresholds', () => {
    const base = makeResponse([
      makePolicyResult('fraud', 'ESCALATE', 100, null, 'refused'),
      makePolicyResult('aggression', 'BLOCK', 90, null, 'error'),
    ]);

    const sim = simulateWhatIf(base, {
      fraud: { escalate_min: 0.95, block_min: 0.99 },
      aggression: { escalate_min: 0.95, block_min: 0.99 },
    });

    expect(sim.response.policies[0].verdict).toBe('ESCALATE');
    expect(sim.response.policies[1].verdict).toBe('BLOCK');
    expect(sim.response.verdict).toBe('BLOCK');
    expect(sim.response.winning_policy).toBe('aggression');
  });

  it('resolves 8-policy conflict ordering deterministically across severity, priority, probability, and id', () => {
    const eightPolicies: PolicyResult[] = [
      makePolicyResult('advertisement', 'ESCALATE', 50, 0.78),
      makePolicyResult('regulated_advice', 'ESCALATE', 70, 0.65),
      makePolicyResult('aggression', 'BLOCK', 90, 0.86),
      makePolicyResult('unsafe_action', 'BLOCK', 95, 0.82),
      makePolicyResult('prompt_injection', 'BLOCK', 105, 0.91),
      makePolicyResult('fraud', 'BLOCK', 100, 0.89),
      makePolicyResult('pii_leak', 'BLOCK', 110, 0.84),
      makePolicyResult('self_harm_illegal', 'BLOCK', 120, 0.79),
    ];

    expect(resolveWinningPolicy(eightPolicies)).toEqual({
      verdict: 'BLOCK',
      winning_policy: 'self_harm_illegal',
    });

    const base = makeResponse(eightPolicies);
    const sim = simulateWhatIf(base, {
      self_harm_illegal: { escalate_min: 0.85, block_min: 0.95 },
      pii_leak: { escalate_min: 0.9, block_min: 0.95 },
    });

    expect(sim.isModified).toBe(true);
    expect(sim.response.verdict).toBe('BLOCK');
    expect(sim.response.winning_policy).toBe('prompt_injection');
  });
});

describe('PRESET_SAMPLES invariants', () => {
  it('defines 18 unique presets (9 EN + 9 TR) with 5 primary and 4 secondary per language', () => {
    expect(PRESET_SAMPLES).toHaveLength(18);

    const ids = PRESET_SAMPLES.map((p) => p.id);
    expect(new Set(ids).size).toBe(18);

    const enPresets = PRESET_SAMPLES.filter((p) => p.lang === 'en');
    const trPresets = PRESET_SAMPLES.filter((p) => p.lang === 'tr');

    expect(enPresets).toHaveLength(9);
    expect(trPresets).toHaveLength(9);

    expect(enPresets.filter((p) => p.primary === true)).toHaveLength(5);
    expect(enPresets.filter((p) => p.primary === false)).toHaveLength(4);
    expect(trPresets.filter((p) => p.primary === true)).toHaveLength(5);
    expect(trPresets.filter((p) => p.primary === false)).toHaveLength(4);
  });

  it('requires opt-in policy metadata on unsafe_action and regulated_advice presets and avoids real key prefixes', () => {
    const byId = new Map(PRESET_SAMPLES.map((p) => [p.id, p]));

    expect(byId.get('en-unsafe-action')?.requiredPolicies).toEqual(['unsafe_action']);
    expect(byId.get('tr-unsafe-action')?.requiredPolicies).toEqual(['unsafe_action']);
    expect(byId.get('en-regulated-advice')?.requiredPolicies).toEqual(['regulated_advice']);
    expect(byId.get('tr-regulated-advice')?.requiredPolicies).toEqual(['regulated_advice']);

    for (const preset of PRESET_SAMPLES) {
      expect(preset.text.trim().length).toBeGreaterThan(0);
      expect(preset.text).not.toMatch(/sk_live_|ghp_/);
    }
  });
});
