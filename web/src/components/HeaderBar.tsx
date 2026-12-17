import { Shield } from '@phosphor-icons/react';
import type { DemoStatusResponse, ProviderKind } from '../types';
import { DemoStatusStrip } from './DemoStatusStrip';

interface HeaderBarProps {
  demoStatus: DemoStatusResponse | null;
  policyVersion?: string;
  selectedProvider: ProviderKind | '';
  onProviderChange: (next: ProviderKind | '') => void;
}

/**
 * Top utility bar with product title, concise subtitle, and optional hosted demo quota strip.
 */
export function HeaderBar({
  demoStatus,
  policyVersion,
  selectedProvider,
  onProviderChange,
}: HeaderBarProps) {
  return (
    <header className="border-b border-[#27272A] bg-[#09090B]">
      <div className="mx-auto flex max-w-6xl flex-col gap-3 px-4 py-4 sm:px-6 lg:flex-row lg:items-center lg:justify-between">
        <div className="flex items-start gap-3">
          <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded border border-[#27272A] bg-[#111114] text-[#F4F4F5]">
            <Shield size={18} weight="regular" aria-hidden="true" />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h1 className="text-base font-semibold tracking-tight text-[#F4F4F5] sm:text-lg">
                Decision Guardrail
              </h1>
              {policyVersion ? (
                <span className="rounded border border-[#27272A] bg-[#111114] px-1.5 py-0.5 font-mono text-[11px] text-[#A1A1AA]">
                  v{policyVersion}
                </span>
              ) : null}
            </div>
            <p className="text-xs text-[#A1A1AA] sm:text-sm">
              Calibrated 3-zone AI guardrail powered by Decisions APIs
            </p>
          </div>
        </div>

        <DemoStatusStrip
          demoStatus={demoStatus}
          selectedProvider={selectedProvider}
          onProviderChange={onProviderChange}
        />
      </div>
    </header>
  );
}
