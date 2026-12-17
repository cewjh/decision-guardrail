import { useEffect, useMemo, useRef, useState } from 'react';
import {
  buildCurlSnippet,
  evaluateInput,
  fetchDemoStatus,
  fetchPolicies,
} from './api';
import { DeveloperDrawer, type DrawerTab } from './components/DeveloperDrawer';
import { HeaderBar } from './components/HeaderBar';
import { InputPanel } from './components/InputPanel';
import { ProbabilityTracks } from './components/ProbabilityTracks';
import { VerdictCard } from './components/VerdictCard';
import { INITIAL_INPUT_SAMPLE, PRESET_SAMPLES } from './lib/presets';
import { simulateWhatIf } from './lib/whatIf';
import type {
  DemoStatusResponse,
  EvaluateRequest,
  EvaluationResponse,
  PolicyThresholds,
  PresetLang,
  PresetSample,
  ProviderKind,
  PublicPolicyInfo,
} from './types';

export function App() {
  const [policies, setPolicies] = useState<PublicPolicyInfo[]>([]);
  const [policyVersion, setPolicyVersion] = useState<string | undefined>(undefined);
  const [policiesLoading, setPoliciesLoading] = useState(true);
  const [policiesError, setPoliciesError] = useState<string | null>(null);
  const [selectedPolicyIds, setSelectedPolicyIds] = useState<string[]>([]);

  const [demoStatus, setDemoStatus] = useState<DemoStatusResponse | null>(null);

  const [input, setInput] = useState(INITIAL_INPUT_SAMPLE);
  const [activePresetId, setActivePresetId] = useState<string | null>(null);
  const [presetLang, setPresetLang] = useState<PresetLang>('en');
  const [presetsExpanded, setPresetsExpanded] = useState(false);

  const [rawResponse, setRawResponse] = useState<EvaluationResponse | null>(null);
  const [isEvaluating, setIsEvaluating] = useState(false);
  const [evaluateError, setEvaluateError] = useState<string | null>(null);

  // Collapsed-by-default developer drawer state
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [drawerTab, setDrawerTab] = useState<DrawerTab>('whatif');

  // Client-side What-If threshold overrides (zero network calls)
  const [thresholdOverrides, setThresholdOverrides] = useState<
    Record<string, PolicyThresholds>
  >({});

  // BYOK & Provider state (strictly memory-only)
  const [providerOverride, setProviderOverride] = useState<ProviderKind | ''>('');
  const [modelOverride, setModelOverride] = useState('');
  const [baseUrlOverride, setBaseUrlOverride] = useState('');
  const [byokKey, setByokKey] = useState('');
  const [bypassCache, setBypassCache] = useState(false);

  const evalAbortRef = useRef<AbortController | null>(null);

  useEffect(() => {
    const controller = new AbortController();

    async function loadInitial() {
      setPoliciesLoading(true);
      setPoliciesError(null);

      const [policiesResult, demoResult] = await Promise.allSettled([
        fetchPolicies(controller.signal),
        fetchDemoStatus(controller.signal),
      ]);

      if (controller.signal.aborted) {
        return;
      }

      if (policiesResult.status === 'fulfilled') {
        const loaded = policiesResult.value;
        setPolicies(loaded.policies);
        setPolicyVersion(loaded.version);
        const defaults = loaded.policies
          .filter((p) => p.enabled_by_default)
          .map((p) => p.id);
        setSelectedPolicyIds(
          defaults.length > 0 ? defaults : loaded.policies.map((p) => p.id),
        );
      } else {
        setPoliciesError(
          policiesResult.reason instanceof Error
            ? policiesResult.reason.message
            : 'Failed to load policies',
        );
      }
      setPoliciesLoading(false);

      if (demoResult.status === 'fulfilled') {
        setDemoStatus(demoResult.value);
      }
    }

    void loadInitial();

    return () => {
      controller.abort();
      evalAbortRef.current?.abort();
    };
  }, []);

  const buildPayload = (text: string, policyIdsOverride?: string[]): EvaluateRequest => {
    const payload: EvaluateRequest = {
      input: text,
    };

    const effectivePolicies = policyIdsOverride ?? selectedPolicyIds;
    if (effectivePolicies.length > 0) {
      payload.policies = effectivePolicies;
    }
    if (providerOverride) {
      payload.provider = providerOverride;
    }
    if (modelOverride.trim()) {
      payload.model = modelOverride.trim();
    }
    if (byokKey.trim() && baseUrlOverride.trim()) {
      payload.base_url = baseUrlOverride.trim();
    }
    if (bypassCache) {
      payload.bypass_cache = true;
    }

    return payload;
  };

  const runEvaluation = async (textOverride?: string, policyIdsOverride?: string[]) => {
    const targetText = textOverride ?? input;
    const targetPolicies = policyIdsOverride ?? selectedPolicyIds;
    if (!targetText.trim() || targetPolicies.length === 0) {
      return;
    }

    evalAbortRef.current?.abort();
    const controller = new AbortController();
    evalAbortRef.current = controller;

    setIsEvaluating(true);
    setEvaluateError(null);

    try {
      const result = await evaluateInput(
        buildPayload(targetText, targetPolicies),
        byokKey,
        controller.signal,
      );
      if (!controller.signal.aborted) {
        setRawResponse(result);
      }
    } catch (err) {
      if (err instanceof DOMException && err.name === 'AbortError') {
        return;
      }
      setEvaluateError(err instanceof Error ? err.message : 'Evaluation request failed');
    } finally {
      if (!controller.signal.aborted) {
        setIsEvaluating(false);
      }
    }
  };

  const handleSelectPreset = (preset: PresetSample) => {
    if (policiesLoading || selectedPolicyIds.length === 0) {
      return;
    }

    const validRequired = (preset.requiredPolicies ?? []).filter(
      (id) => policies.length === 0 || policies.some((p) => p.id === id),
    );
    const nextPolicyIds =
      validRequired.length > 0
        ? Array.from(new Set([...selectedPolicyIds, ...validRequired]))
        : selectedPolicyIds;

    if (nextPolicyIds.length !== selectedPolicyIds.length) {
      setSelectedPolicyIds(nextPolicyIds);
    }
    setInput(preset.text);
    setActivePresetId(preset.id);
    void runEvaluation(preset.text, nextPolicyIds);
  };

  const handleInputChange = (next: string) => {
    setInput(next);
    if (activePresetId) {
      const matched = PRESET_SAMPLES.find((p) => p.id === activePresetId);
      if (!matched || matched.text !== next) {
        setActivePresetId(null);
      }
    }
  };

  const handleTogglePolicy = (policyId: string) => {
    setSelectedPolicyIds((prev) => {
      if (prev.includes(policyId)) {
        if (prev.length <= 1) {
          return prev;
        }
        return prev.filter((id) => id !== policyId);
      }
      return [...prev, policyId];
    });
  };

  const handleThresholdChange = (policyId: string, next: PolicyThresholds) => {
    setThresholdOverrides((prev) => ({
      ...prev,
      [policyId]: next,
    }));
  };

  const handleResetThresholds = () => {
    setThresholdOverrides({});
  };

  const handleProviderSelect = (next: ProviderKind | '') => {
    const collapseCloudflareToDefault = demoStatus?.default_provider === 'cloudflare_clef';
    const normalized: ProviderKind | '' =
      next === '' || (collapseCloudflareToDefault && next === 'cloudflare_clef') ? '' : next;
    if (normalized !== providerOverride) {
      setModelOverride('');
    }
    setProviderOverride(normalized);
  };

  const simulated = useMemo(() => {
    if (!rawResponse) {
      return null;
    }
    return simulateWhatIf(rawResponse, thresholdOverrides);
  }, [rawResponse, thresholdOverrides]);

  const hasWhatIfModifications = useMemo(() => {
    if (simulated) {
      return simulated.isModified;
    }
    return policies.some((p) => {
      const ov = thresholdOverrides[p.id];
      return (
        ov !== undefined &&
        (Math.abs(ov.escalate_min - p.escalate_min) > 1e-6 ||
          Math.abs(ov.block_min - p.block_min) > 1e-6)
      );
    });
  }, [simulated, policies, thresholdOverrides]);

  const displayResponse = simulated?.response ?? null;

  const curlSnippet = useMemo(() => {
    const origin =
      typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:8787';
    return buildCurlSnippet({
      origin,
      payload: buildPayload(input),
      hasByok: byokKey.trim().length > 0,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [input, selectedPolicyIds, providerOverride, modelOverride, baseUrlOverride, bypassCache, byokKey]);

  return (
    <div className="min-h-screen bg-[#09090B] text-[#F4F4F5]">
      <HeaderBar
        demoStatus={demoStatus}
        policyVersion={policyVersion}
        selectedProvider={providerOverride}
        onProviderChange={handleProviderSelect}
      />

      <main className="mx-auto flex max-w-6xl flex-col gap-5 px-4 py-5 sm:px-6 sm:py-6">
        <div className="grid grid-cols-1 gap-5 lg:grid-cols-12">
          <div className="lg:col-span-6">
            <InputPanel
              input={input}
              onInputChange={handleInputChange}
              presets={PRESET_SAMPLES}
              presetLang={presetLang}
              onPresetLangChange={setPresetLang}
              presetsExpanded={presetsExpanded}
              onTogglePresetsExpanded={() => setPresetsExpanded((prev) => !prev)}
              activePresetId={activePresetId}
              onSelectPreset={handleSelectPreset}
              policies={policies}
              policiesLoading={policiesLoading}
              policiesError={policiesError}
              selectedPolicyIds={selectedPolicyIds}
              onTogglePolicy={handleTogglePolicy}
              isEvaluating={isEvaluating}
              evaluateError={evaluateError}
              onEvaluate={() => void runEvaluation()}
            />
          </div>

          <div className="flex flex-col gap-5 lg:col-span-6">
            <VerdictCard
              response={displayResponse}
              isWhatIfModified={hasWhatIfModifications}
              isEvaluating={isEvaluating}
            />
            <ProbabilityTracks policies={displayResponse?.policies ?? []} />
          </div>
        </div>

        <DeveloperDrawer
          isOpen={drawerOpen}
          onToggle={() => setDrawerOpen((prev) => !prev)}
          activeTab={drawerTab}
          onTabChange={setDrawerTab}
          policies={policies}
          evaluatedPolicies={rawResponse?.policies ?? null}
          thresholdOverrides={thresholdOverrides}
          onThresholdChange={handleThresholdChange}
          onResetThresholds={handleResetThresholds}
          isWhatIfModified={hasWhatIfModifications}
          providerOverride={providerOverride}
          onProviderChange={handleProviderSelect}
          modelOverride={modelOverride}
          onModelChange={setModelOverride}
          baseUrlOverride={baseUrlOverride}
          onBaseUrlChange={setBaseUrlOverride}
          byokKey={byokKey}
          onByokKeyChange={setByokKey}
          bypassCache={bypassCache}
          onBypassCacheChange={setBypassCache}
          curlSnippet={curlSnippet}
          rawResponse={rawResponse}
          isHostedDemo={demoStatus !== null}
          geminiHostedEnabled={demoStatus?.gemini_status?.enabled === true}
        />
      </main>
    </div>
  );
}

export default App;
