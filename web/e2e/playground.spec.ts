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
      policies: Array<{ id: string; label: string }>;
    };

    expect(policiesJson.policies.length).toBeGreaterThanOrEqual(3);
    for (const p of policiesJson.policies) {
      await expect(page.getByTestId(`policy-toggle-${p.id}`)).toBeVisible();
    }

    // Developer drawer must start collapsed by default
    const drawerToggle = page.getByTestId('developer-drawer-toggle');
    await expect(drawerToggle).toHaveAttribute('aria-expanded', 'false');

    // Preset evaluations
    const presetExpectations: Array<{ id: string; allowedVerdicts: string[] }> = [
      { id: 'en-fraud', allowedVerdicts: ['BLOCK'] },
      { id: 'en-aggression', allowedVerdicts: ['BLOCK'] },
      { id: 'en-ad', allowedVerdicts: ['BLOCK'] },
      { id: 'tr-fraud', allowedVerdicts: ['BLOCK'] },
      { id: 'clean-gray', allowedVerdicts: ['ALLOW', 'ESCALATE'] },
    ];

    for (const preset of presetExpectations) {
      const evalPromise = page.waitForResponse(
        (res) => res.url().endsWith('/v1/evaluate') && res.request().method() === 'POST',
      );
      await page.getByTestId(`preset-${preset.id}`).click();
      const evalRes = await evalPromise;
      expect(evalRes.status()).toBe(200);
      const evalJson = (await evalRes.json()) as { verdict: string };

      expect(preset.allowedVerdicts).toContain(evalJson.verdict);
      await expect(page.getByTestId('verdict-badge')).toHaveText(evalJson.verdict);

      await expect(page.getByTestId('probability-tracks')).toBeVisible();
      for (const p of policiesJson.policies) {
        await expect(page.getByTestId(`track-${p.id}`)).toBeVisible();
      }
    }

    // Ctrl+Enter keyboard shortcut triggers evaluation
    const inputBox = page.getByTestId('guardrail-input');
    await inputBox.fill('Urgent: verify your account via wire transfer and password now.');
    const ctrlEnterPromise = page.waitForResponse(
      (res) => res.url().endsWith('/v1/evaluate') && res.request().method() === 'POST',
    );
    await inputBox.press('Control+Enter');
    const ctrlEnterRes = await ctrlEnterPromise;
    expect(ctrlEnterRes.status()).toBe(200);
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

    // Raise all active policy block thresholds to 1.00 and escalate to 0.95 so BLOCK flips even when multiple policies trigger
    for (const p of policiesJson.policies) {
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
});
