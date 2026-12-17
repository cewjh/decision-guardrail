import type { KeyboardEvent } from 'react';
import { Play, Warning } from '@phosphor-icons/react';
import type { PresetSample, PublicPolicyInfo } from '../types';

interface InputPanelProps {
  input: string;
  onInputChange: (next: string) => void;
  presets: PresetSample[];
  activePresetId: string | null;
  onSelectPreset: (preset: PresetSample) => void;
  policies: PublicPolicyInfo[];
  policiesLoading: boolean;
  policiesError: string | null;
  selectedPolicyIds: string[];
  onTogglePolicy: (policyId: string) => void;
  isEvaluating: boolean;
  evaluateError: string | null;
  onEvaluate: () => void;
}

/**
 * Left playground pane with 5 one-click presets, keyboard-shortcut textarea,
 * dynamic policy toggles from GET /v1/policies, and primary Evaluate trigger.
 */
export function InputPanel({
  input,
  onInputChange,
  presets,
  activePresetId,
  onSelectPreset,
  policies,
  policiesLoading,
  policiesError,
  selectedPolicyIds,
  onTogglePolicy,
  isEvaluating,
  evaluateError,
  onEvaluate,
}: InputPanelProps) {
  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault();
      if (!isEvaluating && input.trim().length > 0 && selectedPolicyIds.length > 0) {
        onEvaluate();
      }
    }
  };

  const canEvaluate = !isEvaluating && input.trim().length > 0 && selectedPolicyIds.length > 0;

  return (
    <section
      aria-labelledby="input-panel-heading"
      className="flex flex-col gap-4 rounded-md border border-[#27272A] bg-[#111114] p-4 sm:p-5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="input-panel-heading" className="text-sm font-semibold text-[#F4F4F5]">
          Input &amp; Active Policies
        </h2>
        <span className="text-xs text-[#A1A1AA]">Click a preset to evaluate</span>
      </div>

      {/* Five 1-click preset chips */}
      <div className="flex flex-wrap gap-1.5" role="group" aria-label="Sample presets">
        {presets.map((preset) => {
          const isActive = activePresetId === preset.id;
          return (
            <button
              key={preset.id}
              type="button"
              data-testid={`preset-${preset.id}`}
              disabled={isEvaluating}
              onClick={() => onSelectPreset(preset)}
              className={`rounded border px-2.5 py-1 text-xs font-medium transition-colors disabled:opacity-50 ${
                isActive
                  ? 'border-[#F4F4F5] bg-[#18181B] text-[#F4F4F5]'
                  : 'border-[#27272A] bg-[#09090B] text-[#A1A1AA] hover:border-[#3F3F46] hover:text-[#F4F4F5]'
              }`}
            >
              {preset.label}
            </button>
          );
        })}
      </div>

      {/* Input Textarea */}
      <div className="flex flex-col gap-1.5">
        <label htmlFor="guardrail-input" className="text-xs font-medium text-[#A1A1AA]">
          Text to evaluate
        </label>
        <textarea
          id="guardrail-input"
          data-testid="guardrail-input"
          rows={6}
          value={input}
          onChange={(e) => onInputChange(e.target.value)}
          onKeyDown={handleKeyDown}
          placeholder="Paste user message, prompt, or listing text to score..."
          className="w-full resize-y rounded border border-[#27272A] bg-[#09090B] px-3 py-2.5 font-sans text-sm leading-relaxed text-[#F4F4F5] placeholder:text-[#71717A] focus:border-[#52525B]"
        />
      </div>

      {/* Dynamic Policy Toggles from GET /v1/policies */}
      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between">
          <span className="text-xs font-medium text-[#A1A1AA]">
            Policies ({selectedPolicyIds.length}/{policies.length} active)
          </span>
          {policiesLoading ? (
            <span className="font-mono text-xs text-[#A1A1AA]">Loading...</span>
          ) : null}
        </div>

        {policiesError ? (
          <div
            role="alert"
            className="flex items-start gap-2 rounded border border-[#EF4444]/40 bg-[#EF4444]/10 px-3 py-2 text-xs text-[#F4F4F5]"
          >
            <Warning size={15} weight="regular" className="mt-0.5 shrink-0 text-[#EF4444]" aria-hidden="true" />
            <span>{policiesError}</span>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-1 xl:grid-cols-2">
            {policies.map((policy) => {
              const checked = selectedPolicyIds.includes(policy.id);
              const isLastActive = checked && selectedPolicyIds.length === 1;

              return (
                <label
                  key={policy.id}
                  data-testid={`policy-toggle-${policy.id}`}
                  title={
                    isLastActive
                      ? 'At least one policy must remain enabled'
                      : policy.description
                  }
                  className={`flex cursor-pointer items-start gap-2.5 rounded border px-3 py-2 transition-colors ${
                    checked
                      ? 'border-[#3F3F46] bg-[#18181B]'
                      : 'border-[#27272A] bg-[#09090B] opacity-75 hover:opacity-100'
                  }`}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    disabled={isLastActive}
                    onChange={() => onTogglePolicy(policy.id)}
                    className="mt-0.5 h-4 w-4 shrink-0 rounded border-[#3F3F46] bg-[#09090B] accent-[#F4F4F5]"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium text-[#F4F4F5]">
                      {policy.label}
                    </div>
                    <div className="mt-0.5 flex flex-wrap items-center gap-x-2 font-mono text-[11px] text-[#A1A1AA]">
                      <span>{policy.id}</span>
                      <span>
                        esc {policy.escalate_min.toFixed(2)} / blk {policy.block_min.toFixed(2)}
                      </span>
                    </div>
                  </div>
                </label>
              );
            })}
          </div>
        )}
      </div>

      {evaluateError ? (
        <div
          role="alert"
          data-testid="evaluate-error"
          className="flex items-start gap-2 rounded border border-[#EF4444]/40 bg-[#EF4444]/10 px-3 py-2 text-xs text-[#F4F4F5]"
        >
          <Warning size={15} weight="regular" className="mt-0.5 shrink-0 text-[#EF4444]" aria-hidden="true" />
          <span>{evaluateError}</span>
        </div>
      ) : null}

      {/* Evaluate Action Row */}
      <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
        <div className="flex items-center gap-3 text-xs text-[#A1A1AA]">
          <span className="font-mono">{input.length.toLocaleString()} chars</span>
          <span className="hidden sm:inline">Ctrl/Cmd + Enter</span>
        </div>

        <button
          type="button"
          data-testid="evaluate-btn"
          disabled={!canEvaluate}
          onClick={onEvaluate}
          className="inline-flex items-center gap-2 rounded border border-[#F4F4F5] bg-[#F4F4F5] px-4 py-2 text-xs font-semibold text-[#09090B] transition-colors hover:bg-[#E4E4E7] disabled:cursor-not-allowed disabled:border-[#27272A] disabled:bg-[#18181B] disabled:text-[#71717A]"
        >
          <Play size={14} weight="regular" aria-hidden="true" />
          <span>{isEvaluating ? 'Evaluating...' : 'Evaluate'}</span>
        </button>
      </div>
    </section>
  );
}
