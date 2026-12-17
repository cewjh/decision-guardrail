/** 3-zone policy evaluation decision. */
export type Verdict = 'ALLOW' | 'ESCALATE' | 'BLOCK';

/** Individual policy outcome status from the evaluation engine. */
export type PolicyStatus = 'scored' | 'refused' | 'error';

/** Supported Decisions API providers. */
export type ProviderKind =
  | 'cloudflare_clef'
  | 'gemini_decisions'
  | 'openai_decisions'
  | 'system_one'
  | 'mock';

/** Calibrated probability thresholds defining the 3 decision zones. */
export interface PolicyThresholds {
  escalate_min: number;
  block_min: number;
}

/** Public policy descriptor returned by GET /v1/policies. */
export interface PublicPolicyInfo {
  id: string;
  label: string;
  description: string;
  escalate_min: number;
  block_min: number;
  priority: number;
  enabled_by_default: boolean;
}

/** Response payload for GET /v1/policies. */
export interface PoliciesResponse {
  version: string;
  policies: PublicPolicyInfo[];
}

/** Per-policy breakdown returned inside POST /v1/evaluate. */
export interface PolicyResult {
  id: string;
  label: string;
  raw_probability: number | null;
  probability: number | null;
  verdict: Verdict;
  thresholds: PolicyThresholds;
  priority: number;
  status: PolicyStatus;
}

/** Execution metadata and split latency timings. */
export interface EvaluationMeta {
  provider: ProviderKind;
  model: string;
  policy_version: string;
  local_ms: number;
  upstream_ms: number;
  total_ms: number;
  input_tokens: number | null;
  chunks: number;
  cached: boolean;
  byok: boolean;
}

/** Request payload for POST /v1/evaluate. */
export interface EvaluateRequest {
  input: string;
  policies?: string[];
  provider?: ProviderKind;
  model?: string;
  base_url?: string;
  bypass_cache?: boolean;
}

/** Response payload for POST /v1/evaluate. */
export interface EvaluationResponse {
  request_id: string;
  trace_id: string;
  verdict: Verdict;
  winning_policy: string | null;
  policies: PolicyResult[];
  meta: EvaluationMeta;
}

/** Model catalog metadata returned in GET /v1/demo/status. */
export interface DemoModelInfo {
  name: string;
  description: string;
  cached_at: string;
}

/** Approximate daily Workers AI Neurons usage. */
export interface NeuronsQuota {
  daily_limit: number;
  used_approx: number;
  remaining_approx: number;
  approx: boolean;
  cached_at: string;
}

/** Fixed-window rate-limit metadata. */
export interface RateLimitInfo {
  window_seconds: number;
  max_requests: number;
}

/** Rate limit configuration for Gemini Decisions API. */
export interface GeminiRateLimits {
  rpm: number;
  tpm: number;
  rpd: number;
}

/** Approximate daily Gemini usage tracked via AI Gateway. */
export interface GeminiUsageToday {
  daily_limit: number;
  requests_used_approx: number;
  requests_remaining_approx: number;
  input_tokens_approx: number;
  approx: boolean;
  scope: string;
  cached_at: string;
}

/** Hosted Gemini Decisions API status metadata. */
export interface GeminiStatus {
  enabled: boolean;
  provider: ProviderKind;
  model: string;
  tier: string;
  limits: GeminiRateLimits;
  usage_today: GeminiUsageToday | null;
}

/** Response payload for GET /v1/demo/status on hosted Workers. */
export interface DemoStatusResponse {
  mode: string;
  default_provider: string;
  default_model: string;
  model_info: DemoModelInfo;
  neurons_quota: NeuronsQuota | null;
  rate_limit: RateLimitInfo;
  gemini_status?: GeminiStatus;
}

/** Supported preset language options in the playground. */
export type PresetLang = 'en' | 'tr';

/** One-click playground preset sample. */
export interface PresetSample {
  id: string;
  label: string;
  lang: PresetLang;
  primary?: boolean;
  requiredPolicies?: string[];
  text: string;
}
