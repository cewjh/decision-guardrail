import type {
  DemoStatusResponse,
  EvaluateRequest,
  EvaluationResponse,
  PoliciesResponse,
} from './types';

interface ApiErrorBody {
  error?: string;
}

/**
 * Fetches active policy metadata and thresholds from GET /v1/policies.
 */
export async function fetchPolicies(signal?: AbortSignal): Promise<PoliciesResponse> {
  const res = await fetch('/v1/policies', {
    method: 'GET',
    headers: { Accept: 'application/json' },
    signal,
  });

  if (!res.ok) {
    throw new Error(`Failed to load policies (HTTP ${res.status})`);
  }

  return (await res.json()) as PoliciesResponse;
}

/**
 * Fetches hosted Cloudflare demo status from GET /v1/demo/status.
 * Returns null gracefully in self-hosted mode (404 or available: false).
 */
export async function fetchDemoStatus(signal?: AbortSignal): Promise<DemoStatusResponse | null> {
  try {
    const res = await fetch('/v1/demo/status', {
      method: 'GET',
      headers: { Accept: 'application/json' },
      signal,
    });

    if (!res.ok) {
      return null;
    }

    const data = (await res.json()) as Partial<DemoStatusResponse> & { available?: boolean };
    if (data.available === false || data.mode !== 'hosted_demo') {
      return null;
    }

    return data as DemoStatusResponse;
  } catch {
    return null;
  }
}

/**
 * Evaluates text against active policies via POST /v1/evaluate.
 * Attaches X-Decision-Api-Key only in request headers when provided in memory.
 */
export async function evaluateInput(
  payload: EvaluateRequest,
  byokKey?: string,
  signal?: AbortSignal,
): Promise<EvaluationResponse> {
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    Accept: 'application/json',
  };

  const trimmedKey = byokKey?.trim();
  if (trimmedKey) {
    headers['X-Decision-Api-Key'] = trimmedKey;
  }

  const res = await fetch('/v1/evaluate', {
    method: 'POST',
    headers,
    body: JSON.stringify(payload),
    signal,
  });

  if (!res.ok) {
    let message = `Evaluation failed (HTTP ${res.status})`;
    try {
      const errBody = (await res.json()) as ApiErrorBody;
      if (errBody.error) {
        message = errBody.error;
      }
    } catch {
      // Preserve HTTP status fallback if error body is non-JSON.
    }
    throw new Error(message);
  }

  return (await res.json()) as EvaluationResponse;
}

export interface CurlSnippetOptions {
  origin: string;
  payload: EvaluateRequest;
  hasByok: boolean;
}

/**
 * Generates a copy-safe cURL snippet for the API Inspector.
 * Never accepts or echoes raw BYOK secrets; always emits <YOUR_API_KEY>.
 */
export function buildCurlSnippet({ origin, payload, hasByok }: CurlSnippetOptions): string {
  const baseUrl = origin.replace(/\/+$/, '');
  const jsonBody = JSON.stringify(payload, null, 2);
  const escapedBody = jsonBody.replace(/'/g, "'\\''");

  const lines = [
    `curl -sS -X POST '${baseUrl}/v1/evaluate' \\`,
    `  -H 'Content-Type: application/json' \\`,
  ];

  if (hasByok) {
    lines.push(`  -H 'X-Decision-Api-Key: <YOUR_API_KEY>' \\`);
  }

  lines.push(`  -d '${escapedBody}'`);
  return lines.join('\n');
}
