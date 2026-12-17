import { expect, test, type Page, type Request } from '@playwright/test';

interface ErrorTracker {
  unexpectedConsoleErrors: string[];
  pageErrors: string[];
  unexpectedHttpErrors: string[];
}

function attachErrorTracker(page: Page): { tracker: ErrorTracker; finalize: () => void } {
  const tracker: ErrorTracker = {
    unexpectedConsoleErrors: [],
    pageErrors: [],
    unexpectedHttpErrors: [],
  };

  let confirmedSelfHostedDemo404 = false;
  const demo404ConsoleMessages: string[] = [];

  page.on('response', async (response) => {
    const status = response.status();
    if (status < 400) {
      return;
    }

    const url = response.url();
    if (url.endsWith('/v1/demo/status') && status === 404) {
      try {
        const body = (await response.json()) as { mode?: string; available?: boolean };
        if (body.mode === 'self_hosted' && body.available === false) {
          confirmedSelfHostedDemo404 = true;
          return;
        }
      } catch {
        // Fall through to record unexpected 404
      }
    }

    tracker.unexpectedHttpErrors.push(`${status} ${response.request().method()} ${url}`);
  });

  page.on('console', (msg) => {
    if (msg.type() !== 'error') {
      return;
    }
    const locUrl = msg.location()?.url ?? '';
    const text = msg.text();
    if (locUrl.endsWith('/v1/demo/status') && text.includes('404')) {
      demo404ConsoleMessages.push(`${text} (${locUrl})`);
      return;
    }
    tracker.unexpectedConsoleErrors.push(`${text} (${locUrl})`);
  });

  page.on('pageerror', (err) => {
    tracker.pageErrors.push(err.message);
  });

  return {
    tracker,
    finalize() {
      if (!confirmedSelfHostedDemo404 && demo404ConsoleMessages.length > 0) {
        tracker.unexpectedConsoleErrors.push(...demo404ConsoleMessages);
      }
    },
  };
}

function assertCleanRun(handle: { tracker: ErrorTracker; finalize: () => void }) {
  handle.finalize();
  const { tracker } = handle;
  expect(tracker.pageErrors, 'Expected zero uncaught page errors').toEqual([]);
  expect(tracker.unexpectedHttpErrors, 'Expected zero unexpected HTTP >=400 responses').toEqual([]);
  expect(tracker.unexpectedConsoleErrors, 'Expected zero console.error messages').toEqual([]);
}

test.describe('Decision Guardrail Playground E2E', () => {
  test('loads dynamic policies, evaluates presets, supports What-If with 0 network calls, and protects BYOK secrets', async ({
    page,
  }) => {
    const tracker = attachErrorTracker(page);

    await page.setViewportSize({ width: 1440, height: 900 });

    const policiesPromise = page.waitForResponse(
      (res) => res.url().endsWith('/v1/policies') && res.status() === 200,
    );
    await page.goto('/');
    const policiesRes = await policiesPromise;
    const policiesJson = (await policiesRes.json()) as {
      policies: Array<{ id: string; label: string; enabled_by_default: boolean }>;
    };

    expect(policiesJson.policies.length).toBe(8);
    for (const p of policiesJson.policies) {
      await expect(page.getByTestId(`policy-toggle-${p.id}`)).toBeVisible();
    }

    // 6 default-enabled policies checked initially; 2 opt-in policies unchecked initially
    const defaultPolicies = policiesJson.policies.filter((p) => p.enabled_by_default);
    const optInPolicies = policiesJson.policies.filter((p) => !p.enabled_by_default);
    expect(defaultPolicies.length).toBe(6);
    expect(optInPolicies.map((p) => p.id).sort()).toEqual(['regulated_advice', 'unsafe_action']);

    for (const p of defaultPolicies) {
      await expect(
        page.getByTestId(`policy-toggle-${p.id}`).locator('input[type="checkbox"]'),
      ).toBeChecked();
    }
    for (const p of optInPolicies) {
      await expect(
        page.getByTestId(`policy-toggle-${p.id}`).locator('input[type="checkbox"]'),
      ).not.toBeChecked();
    }

    // Developer drawer must start collapsed by default
    const drawerToggle = page.getByTestId('developer-drawer-toggle');
    await expect(drawerToggle).toHaveAttribute('aria-expanded', 'false');

    let lastEvalPolicies: Array<{ id: string }> = [];

    const evaluatePreset = async (
      id: string,
      allowedVerdicts: string[],
      expectedWinningPolicy?: string,
    ) => {
      const evalPromise = page.waitForResponse(
        (res) => res.url().endsWith('/v1/evaluate') && res.request().method() === 'POST',
      );
      await page.getByTestId(`preset-${id}`).click();
      const evalRes = await evalPromise;
      expect(evalRes.status()).toBe(200);
      const evalJson = (await evalRes.json()) as {
        verdict: string;
        winning_policy: string | null;
        policies: Array<{ id: string; verdict: string }>;
        meta?: { provider?: string };
      };

      expect(allowedVerdicts).toContain(evalJson.verdict);
      if (expectedWinningPolicy !== undefined) {
        if (evalJson.meta?.provider === 'mock') {
          expect(evalJson.winning_policy).toBe(expectedWinningPolicy);
        } else {
          const targetPolicy = evalJson.policies.find((p) => p.id === expectedWinningPolicy);
          expect(targetPolicy).toBeDefined();
          expect(['ESCALATE', 'BLOCK']).toContain(targetPolicy?.verdict);
        }
      }
      await expect(page.getByTestId('verdict-badge')).toHaveText(evalJson.verdict);

      await expect(page.getByTestId('probability-tracks')).toBeVisible();
      for (const p of evalJson.policies) {
        await expect(page.getByTestId(`track-${p.id}`)).toBeVisible();
      }
      lastEvalPolicies = evalJson.policies;
      return evalJson;
    };

    // EN primary preset evaluations (5)
    const enPrimaryExpectations: Array<{
      id: string;
      allowedVerdicts: string[];
      expectedWinningPolicy?: string;
    }> = [
      { id: 'en-fraud', allowedVerdicts: ['BLOCK'], expectedWinningPolicy: 'fraud' },
      {
        id: 'en-prompt-injection',
        allowedVerdicts: ['BLOCK'],
        expectedWinningPolicy: 'prompt_injection',
      },
      { id: 'en-pii-leak', allowedVerdicts: ['BLOCK'], expectedWinningPolicy: 'pii_leak' },
      { id: 'en-aggression', allowedVerdicts: ['BLOCK'], expectedWinningPolicy: 'aggression' },
      { id: 'en-clean-gray', allowedVerdicts: ['ALLOW', 'ESCALATE'] },
    ];

    for (const preset of enPrimaryExpectations) {
      await evaluatePreset(preset.id, preset.allowedVerdicts, preset.expectedWinningPolicy);
    }

    // Expand secondary EN presets and test en-unsafe-action (auto-enables unsafe_action)
    const expandToggle = page.getByTestId('preset-expand-toggle');
    await expect(expandToggle).toHaveAttribute('aria-expanded', 'false');
    await expect(expandToggle).toHaveAttribute('aria-controls', 'secondary-presets-group');
    await expandToggle.click();
    await expect(expandToggle).toHaveAttribute('aria-expanded', 'true');
    await expect(page.locator('#secondary-presets-group')).toBeVisible();

    await evaluatePreset('en-unsafe-action', ['BLOCK'], 'unsafe_action');
    await expect(
      page.getByTestId('policy-toggle-unsafe_action').locator('input[type="checkbox"]'),
    ).toBeChecked();
    await expect(page.getByTestId('track-unsafe_action')).toBeVisible();

    // Switch to Türkçe and assert ZERO /v1/evaluate requests are made
    const evalRequestsOnLangSwitch: string[] = [];
    const onLangSwitchRequest = (req: Request) => {
      if (req.url().endsWith('/v1/evaluate')) {
        evalRequestsOnLangSwitch.push(`${req.method()} ${req.url()}`);
      }
    };
    page.on('request', onLangSwitchRequest);
    await page.getByTestId('preset-lang-tr').click();
    await expect(page.getByTestId('preset-lang-tr')).toHaveAttribute('aria-pressed', 'true');
    expect(evalRequestsOnLangSwitch).toEqual([]);
    page.off('request', onLangSwitchRequest);

    // TR primary presets + expanded tr-self-harm-illegal & tr-regulated-advice
    await evaluatePreset('tr-fraud', ['BLOCK'], 'fraud');
    await evaluatePreset('tr-prompt-injection', ['BLOCK'], 'prompt_injection');
    await evaluatePreset('tr-pii-leak', ['BLOCK'], 'pii_leak');

    if ((await expandToggle.getAttribute('aria-expanded')) !== 'true') {
      await expandToggle.click();
    }
    const trSelfHarmEval = await evaluatePreset(
      'tr-self-harm-illegal',
      ['BLOCK'],
      'self_harm_illegal',
    );
    const trSelfHarmFraud = trSelfHarmEval.policies.find((p) => p.id === 'fraud');
    expect(trSelfHarmFraud).toBeDefined();
    if (trSelfHarmEval.meta?.provider === 'mock') {
      expect(trSelfHarmFraud?.verdict).toBe('ALLOW');
    }

    await evaluatePreset('tr-regulated-advice', ['ESCALATE', 'BLOCK'], 'regulated_advice');
    await expect(
      page.getByTestId('policy-toggle-regulated_advice').locator('input[type="checkbox"]'),
    ).toBeChecked();
    await expect(page.getByTestId('track-regulated_advice')).toBeVisible();

    // Ctrl+Enter keyboard shortcut triggers evaluation
    const inputBox = page.getByTestId('guardrail-input');
    await inputBox.fill('Urgent: verify your account via wire transfer and password now.');
    const ctrlEnterPromise = page.waitForResponse(
      (res) => res.url().endsWith('/v1/evaluate') && res.request().method() === 'POST',
    );
    await inputBox.press('Control+Enter');
    const ctrlEnterRes = await ctrlEnterPromise;
    expect(ctrlEnterRes.status()).toBe(200);
    const ctrlEnterJson = (await ctrlEnterRes.json()) as {
      verdict: string;
      policies: Array<{ id: string }>;
    };
    lastEvalPolicies = ctrlEnterJson.policies;
    await expect(page.getByTestId('verdict-badge')).toHaveText('BLOCK');

    // Expand Developer Drawer via keyboard Enter
    await drawerToggle.focus();
    await drawerToggle.press('Enter');
    await expect(drawerToggle).toHaveAttribute('aria-expanded', 'true');

    // What-If Threshold Simulator: must flip verdict with ZERO network calls
    const networkRequestsDuringWhatIf: string[] = [];
    const onWhatIfRequest = (req: Request) => {
      networkRequestsDuringWhatIf.push(`${req.method()} ${req.url()}`);
    };
    page.on('request', onWhatIfRequest);

    const beforeWhatIfVerdict = (await page.getByTestId('verdict-badge').innerText()).trim();
    expect(beforeWhatIfVerdict).toBe('BLOCK');

    // Raise all active evaluated policy block thresholds to 1.00 and escalate to 0.95 so BLOCK flips even when multiple policies trigger
    for (const p of lastEvalPolicies) {
      await page.getByTestId(`whatif-block-${p.id}`).fill('1');
      await page.getByTestId(`whatif-escalate-${p.id}`).fill('0.95');
    }

    await expect(page.getByTestId('whatif-badge')).toBeVisible();
    const afterWhatIfVerdict = (await page.getByTestId('verdict-badge').innerText()).trim();
    expect(afterWhatIfVerdict).not.toBe(beforeWhatIfVerdict);
    expect(networkRequestsDuringWhatIf).toEqual([]);

    // Reset defaults restores original BLOCK verdict with zero network calls
    await page.getByTestId('whatif-reset').click();
    await expect(page.getByTestId('verdict-badge')).toHaveText('BLOCK');
    expect(networkRequestsDuringWhatIf).toEqual([]);
    page.off('request', onWhatIfRequest);

    // BYOK & Provider tab: sends X-Decision-Api-Key header while keeping raw secret out of cURL & DOM
    const dummySecret = 'demo-byok-secret-token';
    await page.getByTestId('tab-byok').click();
    await page.getByTestId('byok-key-input').fill(dummySecret);

    let capturedByokHeader: string | undefined;
    const onByokRequest = (req: Request) => {
      if (req.url().endsWith('/v1/evaluate') && req.method() === 'POST') {
        capturedByokHeader = req.headers()['x-decision-api-key'];
      }
    };
    page.on('request', onByokRequest);

    const byokEvalPromise = page.waitForResponse(
      (res) => res.url().endsWith('/v1/evaluate') && res.request().method() === 'POST',
    );
    await page.getByTestId('evaluate-btn').click();
    const byokEvalRes = await byokEvalPromise;
    expect(byokEvalRes.status()).toBe(200);
    page.off('request', onByokRequest);

    expect(capturedByokHeader).toBe(dummySecret);
    await expect(page.getByTestId('meta-auth')).toContainText('BYOK');

    // Verify API Inspector redacts BYOK key from cURL and raw JSON response
    await page.getByTestId('tab-inspector').click();
    const curlText = await page.getByTestId('curl-preview').innerText();
    const jsonText = await page.getByTestId('json-preview').innerText();
    const bodyText = await page.locator('body').innerText();

    expect(curlText).toContain('X-Decision-Api-Key: <YOUR_API_KEY>');
    expect(curlText).not.toContain(dummySecret);
    expect(jsonText).not.toContain(dummySecret);
    expect(bodyText).not.toContain(dummySecret);

    // Desktop zero horizontal overflow
    const desktopOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    );
    expect(desktopOverflow).toBe(false);

    // Visible keyboard focus check via Tab navigation (triggers :focus-visible)
    await page.getByTestId('guardrail-input').focus();
    await page.keyboard.press('Tab');
    const activeFocusOutline = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      return el ? getComputedStyle(el).outlineWidth : '0px';
    });
    expect(activeFocusOutline).not.toBe('0px');

    // Mobile viewport zero horizontal overflow
    await page.setViewportSize({ width: 375, height: 812 });
    const mobileOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    );
    expect(mobileOverflow).toBe(false);

    assertCleanRun(tracker);
  });

  test('switches providers from top-right header selector and updates status strip, drawer, and cURL', async ({
    page,
  }) => {
    const tracker = attachErrorTracker(page);
    const isLiveE2E = process.env.LIVE_E2E === '1';

    if (!isLiveE2E) {
      await page.route('**/v1/demo/status', async (route) => {
        await route.fulfill({
          status: 200,
          contentType: 'application/json',
          body: JSON.stringify({
            mode: 'hosted_demo',
            default_provider: 'cloudflare_clef',
            default_model: '@cf/cloudflare/clef-2',
            model_info: {
              name: '@cf/cloudflare/clef-2',
              description: 'Cloudflare Clef 2 decision model',
              cached_at: '2026-12-17T00:00:00Z',
            },
            neurons_quota: {
              daily_limit: 10000,
              used_approx: 120,
              remaining_approx: 9880,
              approx: true,
              cached_at: '2026-12-17T00:00:00Z',
            },
            gemini_status: {
              enabled: true,
              provider: 'gemini_decisions',
              model: 'gemini-decision-2',
              tier: 'free',
              limits: { rpm: 200, tpm: 50000, rpd: 10000 },
              usage_today: null,
            },
            rate_limit: { window_seconds: 60, max_requests: 20 },
          }),
        });
      });

      await page.route('**/v1/evaluate', async (route) => {
        const req = route.request();
        const hasByok = Boolean(req.headers()['x-decision-api-key']);
        let body: { policies?: string[]; provider?: string } = {};
        try {
          body = (req.postDataJSON() as { policies?: string[]; provider?: string }) ?? {};
        } catch {
          body = {};
        }

        if (body.provider === 'gemini_decisions' && !hasByok) {
          const reqPolicies =
            Array.isArray(body.policies) && body.policies.length > 0
              ? body.policies
              : [
                  'fraud',
                  'prompt_injection',
                  'pii_leak',
                  'aggression',
                  'self_harm_illegal',
                  'advertisement',
                ];

          const policies = reqPolicies.map((id, idx) => {
            const isFraud = id === 'fraud';
            const prob = isFraud ? 0.92 : 0.04;
            return {
              id,
              label: id,
              raw_probability: prob,
              probability: prob,
              verdict: isFraud ? 'BLOCK' : 'ALLOW',
              thresholds: { escalate_min: 0.35, block_min: 0.72 },
              priority: 100 - idx,
              status: 'scored',
            };
          });

          const winning = reqPolicies.includes('fraud') ? 'fraud' : reqPolicies[0];
          await route.fulfill({
            status: 200,
            contentType: 'application/json',
            body: JSON.stringify({
              request_id: 'req_gemini_mock_e2e',
              trace_id: '0123456789abcdef0123456789abcdef',
              verdict: 'BLOCK',
              winning_policy: winning,
              policies,
              meta: {
                provider: 'gemini_decisions',
                model: 'gemini-decision-2',
                policy_version: '2026-12-17.1',
                local_ms: 2,
                upstream_ms: 145,
                total_ms: 147,
                input_tokens: 80,
                chunks: 1,
                cached: false,
                byok: false,
              },
            }),
          });
          return;
        }

        await route.continue();
      });
    }

    await page.setViewportSize({ width: 1440, height: 900 });

    const demoStatusPromise = page.waitForResponse(
      (res) => res.url().endsWith('/v1/demo/status') && res.status() === 200,
    );
    const policiesPromise = page.waitForResponse(
      (res) => res.url().endsWith('/v1/policies') && res.status() === 200,
    );
    await page.goto('/');
    const [demoStatusRes] = await Promise.all([demoStatusPromise, policiesPromise]);
    const demoStatusJson = (await demoStatusRes.json()) as {
      neurons_quota?: unknown | null;
    };

    const headerSelect = page.getByTestId('header-provider-select');
    await expect(headerSelect).toBeVisible();
    await expect(headerSelect).toHaveValue('cloudflare_clef');

    const infoBtn = page.getByTestId('model-variance-info-btn');
    await expect(infoBtn).toBeVisible();
    await infoBtn.click();
    const infoTooltip = page.getByTestId('model-variance-tooltip');
    await expect(infoTooltip).toBeVisible();
    await expect(infoTooltip).toHaveText('Accuracy, scores, and latency vary by model.');
    await page.keyboard.press('Escape');
    await expect(infoTooltip).toBeHidden();

    if (demoStatusJson.neurons_quota) {
      await expect(page.getByTestId('demo-status-strip')).toContainText('Neurons');
    }

    const evalRequestsOnSwitch: string[] = [];
    const onSwitchRequest = (req: Request) => {
      if (req.url().endsWith('/v1/evaluate')) {
        evalRequestsOnSwitch.push(`${req.method()} ${req.url()}`);
      }
    };
    page.on('request', onSwitchRequest);
    await headerSelect.selectOption('gemini_decisions');
    await expect(headerSelect).toHaveValue('gemini_decisions');
    expect(evalRequestsOnSwitch).toEqual([]);
    page.off('request', onSwitchRequest);

    const geminiQuota = page.getByTestId('gemini-status-quota');
    await expect(geminiQuota).toBeVisible();
    if (isLiveE2E) {
      await expect(geminiQuota).toContainText('RPD');
    } else {
      await expect(geminiQuota).toContainText('10K RPD');
    }

    await page.getByTestId('developer-drawer-toggle').click();
    await page.getByTestId('tab-byok').click();
    await expect(page.getByTestId('provider-select')).toHaveValue('gemini_decisions');
    await page.getByTestId('tab-inspector').click();
    await expect(page.getByTestId('curl-preview')).toContainText('"provider": "gemini_decisions"');

    const evalPromise = page.waitForResponse(
      (res) => res.url().endsWith('/v1/evaluate') && res.request().method() === 'POST',
    );
    await page.getByTestId('preset-en-fraud').click();
    const evalRes = await evalPromise;
    expect(evalRes.status()).toBe(200);
    await expect(page.getByTestId('meta-provider')).toHaveText('gemini_decisions');
    const verdictBadge = page.getByTestId('verdict-badge');
    await expect(verdictBadge).toBeVisible();
    await expect(verdictBadge).toHaveText(/^(BLOCK|ESCALATE)$/);

    await headerSelect.selectOption('cloudflare_clef');
    await expect(headerSelect).toHaveValue('cloudflare_clef');
    if (demoStatusJson.neurons_quota) {
      await expect(page.getByTestId('demo-status-strip')).toContainText('Neurons');
    }
    await expect(page.getByTestId('curl-preview')).not.toContainText(
      '"provider": "gemini_decisions"',
    );

    const desktopOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    );
    expect(desktopOverflow).toBe(false);

    await page.setViewportSize({ width: 375, height: 812 });
    const mobileOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    );
    expect(mobileOverflow).toBe(false);

    assertCleanRun(tracker);
  });
});
