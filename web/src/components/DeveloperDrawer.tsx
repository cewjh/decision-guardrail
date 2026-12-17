import { useState } from 'react';
import { CaretDown, Check, Code, Copy, Key, Sliders } from '@phosphor-icons/react';
import type {
  EvaluationResponse,
  PolicyResult,
  PolicyThresholds,
  ProviderKind,
  PublicPolicyInfo,
} from '../types';

export type DrawerTab = 'whatif' | 'byok' | 'inspector';

interface DeveloperDrawerProps {
  isOpen: boolean;
  onToggle: () => void;
  activeTab: DrawerTab;
  onTabChange: (tab: DrawerTab) => void;
  policies: PublicPolicyInfo[];
  evaluatedPolicies: PolicyResult[] | null;
  thresholdOverrides: Record<string, PolicyThresholds>;
  onThresholdChange: (policyId: string, next: PolicyThresholds) => void;
  onResetThresholds: () => void;
  isWhatIfModified: boolean;
  providerOverride: ProviderKind | '';
  onProviderChange: (next: ProviderKind | '') => void;
  modelOverride: string;
  onModelChange: (next: string) => void;
  baseUrlOverride: string;
  onBaseUrlChange: (next: string) => void;
  byokKey: string;
  onByokKeyChange: (next: string) => void;
  bypassCache: boolean;
  onBypassCacheChange: (next: boolean) => void;
  curlSnippet: string;
  rawResponse: EvaluationResponse | null;
  isHostedDemo: boolean;
  geminiHostedEnabled?: boolean;
}

/**
 * Collapsed-by-default developer drawer providing:
 * 1) Client-side What-If Threshold Simulator (zero network requests)
 * 2) Memory-only BYOK & Provider Selector
 * 3) Copy-safe cURL & formatted JSON API Inspector
 */
export function DeveloperDrawer({
  isOpen,
  onToggle,
  activeTab,
  onTabChange,
  policies,
  evaluatedPolicies,
  thresholdOverrides,
  onThresholdChange,
  onResetThresholds,
  isWhatIfModified,
  providerOverride,
  onProviderChange,
  modelOverride,
  onModelChange,
  baseUrlOverride,
  onBaseUrlChange,
  byokKey,
  onByokKeyChange,
  bypassCache,
  onBypassCacheChange,
  curlSnippet,
  rawResponse,
  isHostedDemo,
  geminiHostedEnabled = false,
}: DeveloperDrawerProps) {
  const [copiedCurl, setCopiedCurl] = useState(false);
  const [copiedJson, setCopiedJson] = useState(false);

  const hasByok = byokKey.trim().length > 0;

  const sliderRows = (evaluatedPolicies && evaluatedPolicies.length > 0
    ? evaluatedPolicies.map((p) => ({
        id: p.id,
        label: p.label,
        defaultThresholds: p.thresholds,
        probability: p.probability,
        status: p.status,
      }))
    : policies.map((p) => ({
        id: p.id,
        label: p.label,
        defaultThresholds: {
          escalate_min: p.escalate_min,
          block_min: p.block_min,
        },
        probability: null as number | null,
        status: 'scored' as const,
      })));

  const handleCopy = async (text: string, target: 'curl' | 'json') => {
    try {
      await navigator.clipboard.writeText(text);
      if (target === 'curl') {
        setCopiedCurl(true);
        setTimeout(() => setCopiedCurl(false), 1500);
      } else {
        setCopiedJson(true);
        setTimeout(() => setCopiedJson(false), 1500);
      }
    } catch {
      // Ignore clipboard failures in restricted browser contexts.
    }
  };

  return (
    <section
      aria-label="Developer tools"
      className="rounded-md border border-[#27272A] bg-[#111114]"
    >
      <button
        type="button"
        data-testid="developer-drawer-toggle"
        aria-expanded={isOpen}
        aria-controls="developer-drawer-panel"
        onClick={onToggle}
        className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition-colors hover:bg-[#18181B]"
      >
        <div className="flex flex-wrap items-center gap-2.5">
          <Sliders size={16} weight="regular" className="text-[#A1A1AA]" aria-hidden="true" />
          <span className="text-sm font-semibold text-[#F4F4F5]">Developer Drawer</span>
          <span className="text-xs text-[#A1A1AA]">
            What-If Thresholds · BYOK &amp; Provider · API Inspector
          </span>
          {isWhatIfModified ? (
            <span className="rounded border border-[#F59E0B]/40 bg-[#F59E0B]/10 px-1.5 py-0.5 text-[11px] font-medium text-[#F59E0B]">
              What-If Active
            </span>
          ) : null}
        </div>
        <CaretDown
          size={16}
          weight="regular"
          aria-hidden="true"
          className={`shrink-0 text-[#A1A1AA] transition-transform ${
            isOpen ? 'rotate-180' : ''
          }`}
        />
      </button>

      {isOpen ? (
        <div id="developer-drawer-panel" className="border-t border-[#27272A] p-4 sm:p-5">
          {/* Tab Switcher */}
          <div
            role="tablist"
            aria-label="Developer drawer sections"
            className="flex flex-wrap gap-1.5 border-b border-[#27272A] pb-3"
          >
            <button
              type="button"
              role="tab"
              id="tab-whatif"
              data-testid="tab-whatif"
              aria-selected={activeTab === 'whatif'}
              aria-controls="panel-whatif"
              onClick={() => onTabChange('whatif')}
              className={`inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-medium transition-colors ${
                activeTab === 'whatif'
                  ? 'border-[#F4F4F5] bg-[#18181B] text-[#F4F4F5]'
                  : 'border-[#27272A] bg-[#09090B] text-[#A1A1AA] hover:text-[#F4F4F5]'
              }`}
            >
              <Sliders size={14} weight="regular" aria-hidden="true" />
              <span>What-If Thresholds</span>
            </button>

            <button
              type="button"
              role="tab"
              id="tab-byok"
              data-testid="tab-byok"
              aria-selected={activeTab === 'byok'}
              aria-controls="panel-byok"
              onClick={() => onTabChange('byok')}
              className={`inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-medium transition-colors ${
                activeTab === 'byok'
                  ? 'border-[#F4F4F5] bg-[#18181B] text-[#F4F4F5]'
                  : 'border-[#27272A] bg-[#09090B] text-[#A1A1AA] hover:text-[#F4F4F5]'
              }`}
            >
              <Key size={14} weight="regular" aria-hidden="true" />
              <span>BYOK &amp; Provider</span>
            </button>

            <button
              type="button"
              role="tab"
              id="tab-inspector"
              data-testid="tab-inspector"
              aria-selected={activeTab === 'inspector'}
              aria-controls="panel-inspector"
              onClick={() => onTabChange('inspector')}
              className={`inline-flex items-center gap-1.5 rounded border px-3 py-1.5 text-xs font-medium transition-colors ${
                activeTab === 'inspector'
                  ? 'border-[#F4F4F5] bg-[#18181B] text-[#F4F4F5]'
                  : 'border-[#27272A] bg-[#09090B] text-[#A1A1AA] hover:text-[#F4F4F5]'
              }`}
            >
              <Code size={14} weight="regular" aria-hidden="true" />
              <span>API Inspector</span>
            </button>
          </div>

          {/* Tab 1: What-If Threshold Simulator */}
          {activeTab === 'whatif' ? (
            <div
              role="tabpanel"
              id="panel-whatif"
              aria-labelledby="tab-whatif"
              className="mt-4 flex flex-col gap-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-xs text-[#A1A1AA]">
                  Adjust calibrated thresholds locally in browser memory with zero extra network
                  requests.
                </p>
                <button
                  type="button"
                  data-testid="whatif-reset"
                  disabled={!isWhatIfModified}
                  onClick={onResetThresholds}
                  className="rounded border border-[#27272A] bg-[#09090B] px-2.5 py-1 text-xs font-medium text-[#F4F4F5] hover:border-[#3F3F46] disabled:cursor-not-allowed disabled:opacity-40"
                >
                  Reset defaults
                </button>
              </div>

              <div className="grid grid-cols-1 gap-3 md:grid-cols-2 lg:grid-cols-3">
                {sliderRows.map((row) => {
                  const current = thresholdOverrides[row.id] ?? row.defaultThresholds;

                  const updateEscalate = (val: number) => {
                    const nextEsc = Math.min(val, Number((current.block_min - 0.01).toFixed(2)));
                    onThresholdChange(row.id, {
                      escalate_min: Number(nextEsc.toFixed(2)),
                      block_min: current.block_min,
                    });
                  };

                  const updateBlock = (val: number) => {
                    const nextBlk = Math.max(val, Number((current.escalate_min + 0.01).toFixed(2)));
                    onThresholdChange(row.id, {
                      escalate_min: current.escalate_min,
                      block_min: Number(nextBlk.toFixed(2)),
                    });
                  };

                  return (
                    <div
                      key={row.id}
                      className="flex flex-col gap-3 rounded border border-[#27272A] bg-[#09090B] p-3"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="truncate text-xs font-medium text-[#F4F4F5]">
                          {row.label}
                        </span>
                        <span className="font-mono text-[11px] text-[#A1A1AA]">
                          {row.probability !== null
                            ? `${(row.probability * 100).toFixed(1)}%`
                            : row.id}
                        </span>
                      </div>

                      <div className="flex flex-col gap-1">
                        <div className="flex items-center justify-between text-xs">
                          <label
                            htmlFor={`esc-${row.id}`}
                            className="text-[#A1A1AA]"
                          >
                            Escalate min
                          </label>
                          <span className="font-mono text-[#F59E0B]">
                            {current.escalate_min.toFixed(2)}
                          </span>
                        </div>
                        <input
                          id={`esc-${row.id}`}
                          data-testid={`whatif-escalate-${row.id}`}
                          type="range"
                          min={0}
                          max={0.95}
                          step={0.01}
                          value={current.escalate_min}
                          onChange={(e) => updateEscalate(Number.parseFloat(e.target.value))}
                          className="guardrail-slider w-full"
                        />
                      </div>

                      <div className="flex flex-col gap-1">
                        <div className="flex items-center justify-between text-xs">
                          <label
                            htmlFor={`blk-${row.id}`}
                            className="text-[#A1A1AA]"
                          >
                            Block min
                          </label>
                          <span className="font-mono text-[#EF4444]">
                            {current.block_min.toFixed(2)}
                          </span>
                        </div>
                        <input
                          id={`blk-${row.id}`}
                          data-testid={`whatif-block-${row.id}`}
                          type="range"
                          min={0.05}
                          max={1.0}
                          step={0.01}
                          value={current.block_min}
                          onChange={(e) => updateBlock(Number.parseFloat(e.target.value))}
                          className="guardrail-slider w-full"
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          ) : null}

          {/* Tab 2: BYOK & Provider */}
          {activeTab === 'byok' ? (
            <div
              role="tabpanel"
              id="panel-byok"
              aria-labelledby="tab-byok"
              className="mt-4 flex flex-col gap-4"
            >
              <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <label htmlFor="provider-select" className="text-xs font-medium text-[#A1A1AA]">
                    Decisions API provider
                  </label>
                  <select
                    id="provider-select"
                    data-testid="provider-select"
                    value={providerOverride}
                    onChange={(e) =>
                      onProviderChange(e.target.value as ProviderKind | '')
                    }
                    className="rounded border border-[#27272A] bg-[#09090B] px-3 py-2 text-xs text-[#F4F4F5]"
                  >
                    <option value="">
                      {isHostedDemo
                        ? 'Default Demo (cloudflare_clef)'
                        : 'Server Default (auto)'}
                    </option>
                    <option value="cloudflare_clef">cloudflare_clef (@cf/cloudflare/clef-2)</option>
                    <option value="gemini_decisions">
                      {geminiHostedEnabled
                        ? 'gemini_decisions (gemini-decision-2 · Free Tier)'
                        : 'gemini_decisions (gemini-decision-2)'}
                    </option>
                    <option value="openai_decisions">openai_decisions (gpt-6-luna)</option>
                    <option value="system_one">system_one (jev-1.16.0)</option>
                  </select>
                </div>

                <div className="flex flex-col gap-1.5">
                  <label htmlFor="model-input" className="text-xs font-medium text-[#A1A1AA]">
                    Optional model override
                  </label>
                  <input
                    id="model-input"
                    data-testid="model-input"
                    type="text"
                    value={modelOverride}
                    onChange={(e) => onModelChange(e.target.value)}
                    placeholder="Default for selected provider"
                    className="rounded border border-[#27272A] bg-[#09090B] px-3 py-2 font-mono text-xs text-[#F4F4F5] placeholder:text-[#71717A]"
                  />
                </div>

                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center justify-between">
                    <label htmlFor="byok-key-input" className="text-xs font-medium text-[#A1A1AA]">
                      X-Decision-Api-Key (BYOK)
                    </label>
                    {hasByok ? (
                      <button
                        type="button"
                        onClick={() => onByokKeyChange('')}
                        className="text-[11px] text-[#A1A1AA] underline hover:text-[#F4F4F5]"
                      >
                        Clear key
                      </button>
                    ) : null}
                  </div>
                  <input
                    id="byok-key-input"
                    data-testid="byok-key-input"
                    type="password"
                    autoComplete="off"
                    value={byokKey}
                    onChange={(e) => onByokKeyChange(e.target.value)}
                    placeholder="Enter provider API key for this session"
                    className="rounded border border-[#27272A] bg-[#09090B] px-3 py-2 font-mono text-xs text-[#F4F4F5] placeholder:text-[#71717A]"
                  />
                  <p className="text-[11px] text-[#A1A1AA]">
                    Held in memory for this session only; never logged or stored.
                  </p>
                </div>

                <div className="flex flex-col gap-1.5">
                  <label htmlFor="base-url-input" className="text-xs font-medium text-[#A1A1AA]">
                    Custom base_url (requires BYOK key)
                  </label>
                  <input
                    id="base-url-input"
                    data-testid="base-url-input"
                    type="url"
                    disabled={!hasByok}
                    value={baseUrlOverride}
                    onChange={(e) => onBaseUrlChange(e.target.value)}
                    placeholder={
                      hasByok ? 'https://api.example.com/v1/decisions' : 'Enter BYOK key to enable'
                    }
                    className="rounded border border-[#27272A] bg-[#09090B] px-3 py-2 font-mono text-xs text-[#F4F4F5] placeholder:text-[#71717A] disabled:cursor-not-allowed disabled:opacity-50"
                  />
                </div>
              </div>

              <label className="inline-flex w-fit cursor-pointer items-center gap-2 text-xs text-[#A1A1AA]">
                <input
                  type="checkbox"
                  checked={bypassCache}
                  onChange={(e) => onBypassCacheChange(e.target.checked)}
                  className="h-4 w-4 rounded border-[#3F3F46] bg-[#09090B] accent-[#F4F4F5]"
                />
                <span>Bypass upstream/gateway cache on evaluate</span>
              </label>
            </div>
          ) : null}

          {/* Tab 3: API Inspector */}
          {activeTab === 'inspector' ? (
            <div
              role="tabpanel"
              id="panel-inspector"
              aria-labelledby="tab-inspector"
              className="mt-4 grid grid-cols-1 gap-4 lg:grid-cols-2"
            >
              <div className="flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium text-[#A1A1AA]">cURL request</span>
                  <button
                    type="button"
                    onClick={() => void handleCopy(curlSnippet, 'curl')}
                    className="inline-flex items-center gap-1 rounded border border-[#27272A] bg-[#09090B] px-2 py-1 text-[11px] text-[#F4F4F5] hover:border-[#3F3F46]"
                  >
                    {copiedCurl ? (
                      <>
                        <Check size={12} weight="regular" aria-hidden="true" />
                        <span>Copied</span>
                      </>
                    ) : (
                      <>
                        <Copy size={12} weight="regular" aria-hidden="true" />
                        <span>Copy cURL</span>
                      </>
                    )}
                  </button>
                </div>
                <pre
                  data-testid="curl-preview"
                  className="max-h-72 overflow-auto rounded border border-[#27272A] bg-[#09090B] p-3 font-mono text-xs leading-relaxed text-[#F4F4F5]"
                >
                  {curlSnippet}
                </pre>
              </div>

              <div className="flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium text-[#A1A1AA]">Response JSON</span>
                  <button
                    type="button"
                    disabled={!rawResponse}
                    onClick={() =>
                      rawResponse
                        ? void handleCopy(JSON.stringify(rawResponse, null, 2), 'json')
                        : undefined
                    }
                    className="inline-flex items-center gap-1 rounded border border-[#27272A] bg-[#09090B] px-2 py-1 text-[11px] text-[#F4F4F5] hover:border-[#3F3F46] disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    {copiedJson ? (
                      <>
                        <Check size={12} weight="regular" aria-hidden="true" />
                        <span>Copied</span>
                      </>
                    ) : (
                      <>
                        <Copy size={12} weight="regular" aria-hidden="true" />
                        <span>Copy JSON</span>
                      </>
                    )}
                  </button>
                </div>
                <pre
                  data-testid="json-preview"
                  className="max-h-72 overflow-auto rounded border border-[#27272A] bg-[#09090B] p-3 font-mono text-xs leading-relaxed text-[#F4F4F5]"
                >
                  {rawResponse
                    ? JSON.stringify(rawResponse, null, 2)
                    : '// Run Evaluate to inspect the raw JSON payload.'}
                </pre>
              </div>
            </div>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
