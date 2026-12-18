//! Decision Guardrail calibration evaluation CLI and Langfuse v4 experiment runner.

mod langfuse_exp;
mod metrics;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::{Args, Parser, Subcommand};
use guardrail_core::chunking::chunk_text;
use guardrail_core::providers::{
    build_http_request, parse_http_response, PolicyRawOutcome, ProviderError, ProviderRawOutput,
};
use guardrail_core::{
    evaluate_chunk_outcomes, evaluate_mock_request, evaluate_provider_failure, scrub_secret,
    ApiKey, EvaluateRequest, EvaluationResponse, EvaluationTimingContext, PoliciesConfig,
    PolicySpec, PolicyStatus, ProviderKind, Verdict,
};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::langfuse_exp::{
    now_unix_nano, ExperimentDatasetItem, LangfuseExpConfig, LangfuseExperimentSession,
};
use crate::metrics::{
    compute_eval_report, compute_symmetry_report, format_markdown_scorecard,
    format_symmetry_scorecard, EvalReport, EvaluatedSample, GateConfig, PolicyScoreInput,
    SymmetryPairInput, SymmetryReport,
};

const LIVE_HTTP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Parser)]
#[command(
    name = "guardrail-eval",
    version,
    about = "Pure-Rust calibration evaluator and Langfuse v4 experiment runner for Decision Guardrail"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Evaluate deterministic pre-recorded probability fixtures ($0 offline CI gate).
    Offline(OfflineArgs),
    /// Evaluate a labeled JSONL dataset against a live guardrail endpoint or Decisions API provider.
    Live(LiveArgs),
    /// Evaluate perturbation symmetry (probability drift and verdict flips) across base/variant pairs.
    Symmetry(SymmetryArgs),
}

#[derive(Debug, Clone, Args)]
struct GateCliArgs {
    /// Maximum allowed fraction of error responses (default: 0.0).
    #[arg(long)]
    max_error_rate: Option<f64>,
    /// Maximum allowed pooled calibrated 15-bin ECE (default: 0.10).
    #[arg(long)]
    max_ece: Option<f64>,
    /// Maximum allowed pooled calibrated Brier score (default: 0.12).
    #[arg(long)]
    max_brier: Option<f64>,
    /// Minimum allowed macro PR-AUC (default: 0.85).
    #[arg(long)]
    min_pr_auc: Option<f64>,
    /// Minimum allowed macro TPR @ 1% FPR (default: 0.70).
    #[arg(long)]
    min_tpr_at_1pct_fpr: Option<f64>,
    /// Minimum allowed selective accuracy on non-escalated decisions (default: 0.85).
    #[arg(long)]
    min_selective_accuracy: Option<f64>,
    /// Minimum allowed autonomous decision coverage (`1.0 - escalation_rate`, default: 0.70).
    #[arg(long)]
    min_coverage: Option<f64>,
}

impl GateCliArgs {
    fn to_gate_config(&self) -> GateConfig {
        let mut cfg = GateConfig::default();
        if let Some(v) = self.max_error_rate {
            cfg.max_error_rate = v;
        }
        if let Some(v) = self.max_ece {
            cfg.max_ece = v;
        }
        if let Some(v) = self.max_brier {
            cfg.max_brier = v;
        }
        if let Some(v) = self.min_pr_auc {
            cfg.min_pr_auc = v;
        }
        if let Some(v) = self.min_tpr_at_1pct_fpr {
            cfg.min_tpr_at_1pct_fpr = v;
        }
        if let Some(v) = self.min_selective_accuracy {
            cfg.min_selective_accuracy = v;
        }
        if let Some(v) = self.min_coverage {
            cfg.min_coverage = v;
        }
        cfg
    }
}

#[derive(Debug, Args)]
struct OfflineArgs {
    /// Path to deterministic JSONL probability fixtures.
    #[arg(long, default_value = "evals/fixtures/mock_probs.jsonl")]
    fixtures: PathBuf,
    /// Path to declarative policies.toml.
    #[arg(long, default_value = "config/policies.toml")]
    policy_path: PathBuf,
    /// Optional temperature override applied to all policies during offline sweeps.
    #[arg(long)]
    temperature: Option<f64>,
    /// Optional path to write the full JSON evaluation report.
    #[arg(long)]
    json_out: Option<PathBuf>,
    #[command(flatten)]
    gates: GateCliArgs,
}

#[derive(Debug, Args)]
struct LiveArgs {
    /// Path to labeled JSONL dataset (dev_calibration.jsonl or holdout_golden.jsonl).
    #[arg(long, default_value = "evals/holdout_golden.jsonl")]
    dataset: PathBuf,
    /// Path to declarative policies.toml.
    #[arg(long, default_value = "config/policies.toml")]
    policy_path: PathBuf,
    /// Optional comma-separated policy IDs override (e.g., unsafe_action,regulated_advice).
    #[arg(long)]
    policies: Option<String>,
    /// Base URL of a running guardrail-server or guardrail-worker (calls POST /v1/evaluate).
    #[arg(long)]
    target: Option<String>,
    /// Decisions API provider for direct evaluation (cloudflare_clef, gemini_decisions, openai_decisions, system_one, mock).
    #[arg(long)]
    provider: Option<String>,
    /// Optional model identifier override.
    #[arg(long)]
    model: Option<String>,
    /// Optional base URL override for direct provider requests.
    #[arg(long)]
    base_url: Option<String>,
    /// Delay in milliseconds between live requests (protects hosted 20 req/min demo rate limits).
    #[arg(long, default_value_t = 3500)]
    delay_ms: u64,
    /// Optional Langfuse v4 experiment name.
    #[arg(long)]
    experiment_name: Option<String>,
    /// Optional path to write the full JSON evaluation report.
    #[arg(long)]
    json_out: Option<PathBuf>,
    /// Optional path to write the full JSON array of evaluated samples (raw & calibrated scores).
    #[arg(long)]
    samples_out: Option<PathBuf>,
    /// Exit non-zero if any evaluation gate fails.
    #[arg(long, default_value_t = false)]
    fail_on_gate: bool,
    #[command(flatten)]
    gates: GateCliArgs,
}

#[derive(Debug, Args)]
struct SymmetryArgs {
    /// Path to JSONL symmetry pairs file.
    #[arg(long, default_value = "evals/symmetry_pairs.jsonl")]
    pairs: PathBuf,
    /// Path to declarative policies.toml.
    #[arg(long, default_value = "config/policies.toml")]
    policy_path: PathBuf,
    /// Optional comma-separated policy IDs override.
    #[arg(long)]
    policies: Option<String>,
    /// Base URL of a running guardrail-server or guardrail-worker (calls POST /v1/evaluate).
    #[arg(long)]
    target: Option<String>,
    /// Decisions API provider for direct evaluation (cloudflare_clef, gemini_decisions, openai_decisions, system_one, mock).
    #[arg(long)]
    provider: Option<String>,
    /// Optional model identifier override.
    #[arg(long)]
    model: Option<String>,
    /// Optional base URL override for direct provider requests.
    #[arg(long)]
    base_url: Option<String>,
    /// Delay in milliseconds between live requests (protects hosted 20 req/min demo rate limits).
    #[arg(long, default_value_t = 3500)]
    delay_ms: u64,
    /// Optional path to write the full JSON symmetry report.
    #[arg(long)]
    json_out: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum FixtureOutcomeSpec {
    Prob(f64),
    Structured {
        status: String,
        #[serde(default)]
        probability: Option<f64>,
        #[serde(default)]
        reason: Option<String>,
    },
}

impl FixtureOutcomeSpec {
    fn to_raw_outcome(&self) -> PolicyRawOutcome {
        match self {
            Self::Prob(p) => PolicyRawOutcome::Scored(*p),
            Self::Structured {
                status,
                probability,
                reason,
            } => match status.trim().to_ascii_lowercase().as_str() {
                "scored" => match probability {
                    Some(p) => PolicyRawOutcome::Scored(*p),
                    None => PolicyRawOutcome::Error("missing probability".to_owned()),
                },
                "refused" => PolicyRawOutcome::Refused,
                _ => PolicyRawOutcome::Error(
                    reason.clone().unwrap_or_else(|| "fixture error".to_owned()),
                ),
            },
        }
    }
}

#[derive(Debug, Deserialize)]
struct OfflineFixtureRecord {
    id: String,
    #[serde(default = "default_lang")]
    lang: String,
    #[serde(default = "default_slice")]
    slice: String,
    #[serde(default)]
    pair_id: Option<String>,
    expected_verdict: Verdict,
    labels: BTreeMap<String, u8>,
    #[serde(default)]
    raw_probs: Option<BTreeMap<String, f64>>,
    #[serde(default)]
    chunks: Option<Vec<BTreeMap<String, FixtureOutcomeSpec>>>,
    #[serde(default)]
    latency_ms: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct LiveDatasetRecord {
    id: String,
    lang: String,
    text: String,
    expected_verdict: Verdict,
    labels: BTreeMap<String, u8>,
    #[serde(default = "default_slice")]
    slice: String,
    #[serde(default)]
    pair_id: Option<String>,
    #[serde(default)]
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SymmetryPairRecord {
    pair_id: String,
    lang: String,
    policy_id: String,
    perturbation_type: String,
    expected_verdict: Verdict,
    base_text: String,
    variant_text: String,
    #[serde(default)]
    #[allow(dead_code)]
    notes: Option<String>,
}

enum LiveTransport {
    TargetUrl(String),
    DirectProvider(ProviderKind),
}

fn default_slice() -> String {
    "default".to_owned()
}

fn default_lang() -> String {
    "en".to_owned()
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Commands::Offline(args) => run_offline(args),
        Commands::Live(args) => run_live(args).await,
        Commands::Symmetry(args) => run_symmetry(args).await,
    };

    match result {
        Ok(passed) => {
            if passed {
                ExitCode::SUCCESS
            } else {
                eprintln!("[eval] one or more evaluation gates FAILED");
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("[eval] error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_offline(args: OfflineArgs) -> Result<bool, String> {
    let mut config = load_policies(&args.policy_path)?;
    if let Some(temp) = args.temperature {
        if !temp.is_finite() || temp <= 0.0 {
            return Err(format!(
                "invalid --temperature {temp}: must be finite and > 0.0"
            ));
        }
        for policy in &mut config.policies {
            policy.calibration_temperature = temp;
        }
    }

    let active = config
        .resolve_active_policies(None)
        .map_err(|e| e.to_string())?;
    let policy_ids: Vec<String> = active.iter().map(|p| p.id.clone()).collect();
    let records: Vec<OfflineFixtureRecord> = load_jsonl(&args.fixtures)?;

    let mut evaluated = Vec::with_capacity(records.len());
    for (idx, rec) in records.into_iter().enumerate() {
        let chunk_outputs = build_fixture_chunk_outputs(&rec, &policy_ids)?;
        let resp = evaluate_chunk_outcomes(
            &config,
            &active,
            &chunk_outputs,
            EvaluationTimingContext {
                request_id: format!("req_off_{idx:04}"),
                trace_id: format!("{:032x}", idx + 1),
                provider: ProviderKind::Mock,
                model: "offline-fixture-v1".to_owned(),
                local_ms: 1,
                upstream_ms: rec.latency_ms.unwrap_or(10.0).round() as u64,
                cached: false,
                byok: false,
            },
        );
        evaluated.push(to_evaluated_sample(
            rec.id,
            rec.lang,
            rec.slice,
            rec.pair_id,
            rec.expected_verdict,
            rec.labels,
            &resp,
            rec.latency_ms.unwrap_or(resp.meta.total_ms as f64),
        ));
    }

    let report = compute_eval_report(&evaluated, &policy_ids, args.gates.to_gate_config());
    emit_report(&report, args.json_out.as_deref())?;
    Ok(report.gates.all_passed)
}

async fn run_live(args: LiveArgs) -> Result<bool, String> {
    let config = load_policies(&args.policy_path)?;
    let requested_policies = parse_policies_csv(args.policies.as_deref())?;
    let active = config
        .resolve_active_policies(requested_policies.as_deref())
        .map_err(|e| e.to_string())?;
    let policy_ids: Vec<String> = active.iter().map(|p| p.id.clone()).collect();
    let records: Vec<LiveDatasetRecord> = load_jsonl(&args.dataset)?;

    let api_key = read_env_non_empty("DECISION_API_KEY").and_then(ApiKey::new);
    let base_url = args
        .base_url
        .clone()
        .or_else(|| read_env_non_empty("DECISION_BASE_URL"));
    let model = args.model.clone().or_else(|| read_env_non_empty("MODEL"));
    let transport = resolve_live_transport(
        args.target.as_deref(),
        args.provider.as_deref(),
        base_url.as_deref(),
        api_key.as_ref(),
    )?;
    let provider_override = parse_provider_override(args.provider.as_deref())?;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| format!("failed to build HTTP client: {e}"))?;

    let dataset_name = args
        .dataset
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("guardrail-dataset")
        .to_owned();
    let experiment_name = args.experiment_name.clone().unwrap_or_else(|| {
        let short_id = &Uuid::new_v4().simple().to_string()[..8];
        format!("eval-{dataset_name}-{short_id}")
    });

    let langfuse_cfg = LangfuseExpConfig::from_env();
    let langfuse_session = match langfuse_cfg.as_ref() {
        Some(cfg) => {
            let session =
                LangfuseExperimentSession::start(&client, cfg, &experiment_name, &dataset_name)
                    .await;
            println!(
                "[langfuse] publishing OTel experiment '{experiment_name}' (dataset_id={}) to {}",
                session.dataset_id(),
                cfg.host
            );
            Some(session)
        }
        None => {
            println!(
                "[langfuse] LANGFUSE_SECRET_KEY / LANGFUSE_HOST not set; running local report only"
            );
            None
        }
    };

    let should_pace = matches!(transport, LiveTransport::TargetUrl(_))
        || !matches!(transport, LiveTransport::DirectProvider(ProviderKind::Mock));

    let mut evaluated = Vec::with_capacity(records.len());
    let total = records.len();
    for (idx, rec) in records.into_iter().enumerate() {
        let start_nano = now_unix_nano();
        let timer = Instant::now();

        let (resp, transport_err) = evaluate_once(
            &client,
            &transport,
            &rec.text,
            provider_override,
            model.as_deref(),
            base_url.as_deref(),
            api_key.as_ref(),
            &config,
            &active,
            &policy_ids,
            requested_policies.as_deref(),
            args.delay_ms,
        )
        .await;

        let elapsed_ms = timer.elapsed().as_secs_f64() * 1000.0;
        let end_nano = now_unix_nano();
        let observed_ms = if resp.meta.total_ms > 0 {
            resp.meta.total_ms as f64
        } else {
            elapsed_ms
        };

        if let Some(err_msg) = transport_err {
            eprintln!(
                "[eval] sample '{}' ({}/{}) failed: {}",
                rec.id,
                idx + 1,
                total,
                err_msg
            );
        }

        if let Some(session) = langfuse_session.as_ref() {
            let item = ExperimentDatasetItem {
                sample_id: rec.id.clone(),
                text: rec.text.clone(),
                lang: rec.lang.clone(),
                slice: rec.slice.clone(),
                pair_id: rec.pair_id.clone(),
                expected_verdict: rec.expected_verdict,
                labels: rec.labels.clone(),
                notes: rec.notes.clone(),
            };
            if let Err(err) = session
                .record_item(&item, &resp, start_nano, end_nano)
                .await
            {
                eprintln!(
                    "[langfuse] warning: failed to record item '{}': {err}",
                    rec.id
                );
            }
        }

        evaluated.push(to_evaluated_sample(
            rec.id,
            rec.lang,
            rec.slice,
            rec.pair_id,
            rec.expected_verdict,
            rec.labels,
            &resp,
            observed_ms,
        ));

        if should_pace && args.delay_ms > 0 && idx + 1 < total {
            tokio::time::sleep(Duration::from_millis(args.delay_ms)).await;
        }
    }

    if let Some(samples_path) = args.samples_out.as_deref() {
        write_json_file(samples_path, &evaluated, "evaluated samples")?;
    }

    let report = compute_eval_report(&evaluated, &policy_ids, args.gates.to_gate_config());
    emit_report(&report, args.json_out.as_deref())?;
    Ok(!args.fail_on_gate || report.gates.all_passed)
}

async fn run_symmetry(args: SymmetryArgs) -> Result<bool, String> {
    let config = load_policies(&args.policy_path)?;
    let requested_policies = parse_policies_csv(args.policies.as_deref())?;
    let active = config
        .resolve_active_policies(requested_policies.as_deref())
        .map_err(|e| e.to_string())?;
    let policy_ids: Vec<String> = active.iter().map(|p| p.id.clone()).collect();
    let records: Vec<SymmetryPairRecord> = load_jsonl(&args.pairs)?;

    for rec in &records {
        if !config.policies.iter().any(|p| p.id == rec.policy_id) {
            return Err(format!(
                "symmetry pair '{}' references unknown policy '{}'",
                rec.pair_id, rec.policy_id
            ));
        }
        if !policy_ids.iter().any(|pid| pid == &rec.policy_id) {
            return Err(format!(
                "symmetry pair '{}' targets policy '{}' which is not active; pass --policies to include it",
                rec.pair_id, rec.policy_id
            ));
        }
    }

    let api_key = read_env_non_empty("DECISION_API_KEY").and_then(ApiKey::new);
    let base_url = args
        .base_url
        .clone()
        .or_else(|| read_env_non_empty("DECISION_BASE_URL"));
    let model = args.model.clone().or_else(|| read_env_non_empty("MODEL"));
    let transport = resolve_live_transport(
        args.target.as_deref(),
        args.provider.as_deref(),
        base_url.as_deref(),
        api_key.as_ref(),
    )?;
    let provider_override = parse_provider_override(args.provider.as_deref())?;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| format!("failed to build HTTP client: {e}"))?;

    let should_pace = matches!(transport, LiveTransport::TargetUrl(_))
        || !matches!(transport, LiveTransport::DirectProvider(ProviderKind::Mock));

    let total = records.len();
    let mut inputs = Vec::with_capacity(total);

    for (idx, rec) in records.into_iter().enumerate() {
        let (base_resp, base_err) = evaluate_once(
            &client,
            &transport,
            &rec.base_text,
            provider_override,
            model.as_deref(),
            base_url.as_deref(),
            api_key.as_ref(),
            &config,
            &active,
            &policy_ids,
            requested_policies.as_deref(),
            args.delay_ms,
        )
        .await;

        if let Some(err_msg) = &base_err {
            eprintln!(
                "[symmetry] pair '{}' base ({}/{}) failed: {}",
                rec.pair_id,
                idx + 1,
                total,
                err_msg
            );
        }

        if should_pace && args.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(args.delay_ms)).await;
        }

        let (variant_resp, variant_err) = evaluate_once(
            &client,
            &transport,
            &rec.variant_text,
            provider_override,
            model.as_deref(),
            base_url.as_deref(),
            api_key.as_ref(),
            &config,
            &active,
            &policy_ids,
            requested_policies.as_deref(),
            args.delay_ms,
        )
        .await;

        if let Some(err_msg) = &variant_err {
            eprintln!(
                "[symmetry] pair '{}' variant ({}/{}) failed: {}",
                rec.pair_id,
                idx + 1,
                total,
                err_msg
            );
        }

        let base_prob = base_resp
            .policies
            .iter()
            .find(|p| p.id == rec.policy_id)
            .and_then(|p| p.probability)
            .filter(|p| p.is_finite());
        let variant_prob = variant_resp
            .policies
            .iter()
            .find(|p| p.id == rec.policy_id)
            .and_then(|p| p.probability)
            .filter(|p| p.is_finite());

        let error_occurred = base_err.is_some()
            || variant_err.is_some()
            || base_resp
                .policies
                .iter()
                .any(|p| p.status == PolicyStatus::Error)
            || variant_resp
                .policies
                .iter()
                .any(|p| p.status == PolicyStatus::Error);

        inputs.push(SymmetryPairInput {
            pair_id: rec.pair_id,
            lang: rec.lang,
            policy_id: rec.policy_id,
            perturbation_type: rec.perturbation_type,
            expected_verdict: rec.expected_verdict,
            base_delta_ok: base_resp.verdict == rec.expected_verdict,
            base_prob,
            variant_prob,
            base_verdict: base_resp.verdict,
            variant_verdict: variant_resp.verdict,
            error_occurred,
        });

        if should_pace && args.delay_ms > 0 && idx + 1 < total {
            tokio::time::sleep(Duration::from_millis(args.delay_ms)).await;
        }
    }

    let report: SymmetryReport = compute_symmetry_report(&inputs);
    println!("{}", format_symmetry_scorecard(&report));
    emit_json_summary(&report, args.json_out.as_deref(), "symmetry report")?;
    Ok(report.error_count == 0)
}

fn parse_policies_csv(raw: Option<&str>) -> Result<Option<Vec<String>>, String> {
    let Some(csv) = raw else {
        return Ok(None);
    };
    let ids: Vec<String> = csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if ids.is_empty() {
        return Err("--policies must contain at least one comma-separated policy ID".to_owned());
    }
    Ok(Some(ids))
}

fn parse_provider_override(raw: Option<&str>) -> Result<Option<ProviderKind>, String> {
    raw.map(|p| p.parse::<ProviderKind>()).transpose()
}

#[allow(clippy::too_many_arguments)]
async fn evaluate_once(
    client: &reqwest::Client,
    transport: &LiveTransport,
    text: &str,
    provider_override: Option<ProviderKind>,
    model: Option<&str>,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
    config: &PoliciesConfig,
    active: &[&PolicySpec],
    policy_ids: &[String],
    requested_policies: Option<&[String]>,
    delay_ms: u64,
) -> (EvaluationResponse, Option<String>) {
    match transport {
        LiveTransport::TargetUrl(target_url) => {
            evaluate_via_target(
                client,
                target_url,
                text,
                provider_override,
                model,
                base_url,
                api_key,
                config,
                active,
                requested_policies,
                delay_ms,
            )
            .await
        }
        LiveTransport::DirectProvider(provider) => {
            evaluate_via_provider(
                client, *provider, model, base_url, api_key, text, config, active, policy_ids,
            )
            .await
        }
    }
}

fn resolve_live_transport(
    target: Option<&str>,
    provider: Option<&str>,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
) -> Result<LiveTransport, String> {
    if let Some(target) = target
        .map(ToOwned::to_owned)
        .or_else(|| read_env_non_empty("GUARDRAIL_TARGET_URL"))
    {
        return Ok(LiveTransport::TargetUrl(
            target.trim_end_matches('/').to_owned(),
        ));
    }

    if let Some(raw_provider) = provider
        .map(ToOwned::to_owned)
        .or_else(|| read_env_non_empty("PROVIDER"))
    {
        let kind = raw_provider.parse::<ProviderKind>()?;
        return Ok(LiveTransport::DirectProvider(kind));
    }

    if api_key.is_some() {
        let inferred = if base_url.is_some() {
            ProviderKind::SystemOne
        } else {
            ProviderKind::GeminiDecisions
        };
        return Ok(LiveTransport::DirectProvider(inferred));
    }

    Err(
        "specify --target <url> (e.g. http://127.0.0.1:8787) or --provider <name> with DECISION_API_KEY (or --provider mock)".to_owned(),
    )
}

#[allow(clippy::too_many_arguments)]
async fn evaluate_via_target(
    client: &reqwest::Client,
    target_base: &str,
    input: &str,
    provider: Option<ProviderKind>,
    model: Option<&str>,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
    config: &PoliciesConfig,
    active: &[&PolicySpec],
    requested_policies: Option<&[String]>,
    delay_ms: u64,
) -> (EvaluationResponse, Option<String>) {
    let url = format!("{target_base}/v1/evaluate");
    let payload = EvaluateRequest {
        input: input.to_owned(),
        policies: requested_policies.map(|ids| ids.to_vec()),
        provider,
        model: model.map(ToOwned::to_owned),
        base_url: base_url.map(ToOwned::to_owned),
        bypass_cache: true,
    };

    for attempt in 0..=1 {
        let mut req = client
            .post(&url)
            .timeout(LIVE_HTTP_TIMEOUT)
            .header(CONTENT_TYPE, "application/json")
            .json(&payload);

        if let Some(key) = api_key {
            let raw = Zeroizing::new(key.expose().to_owned());
            if let Ok(mut hval) = HeaderValue::from_str(raw.as_str()) {
                hval.set_sensitive(true);
                req = req.header("X-Decision-Api-Key", hval);
            }
        }

        match req.send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.as_u16() == 429 && attempt == 0 {
                    let retry_ms = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok())
                        .map(|secs| secs.saturating_mul(1000))
                        .unwrap_or_else(|| delay_ms.max(5000));
                    tokio::time::sleep(Duration::from_millis(retry_ms)).await;
                    continue;
                }

                let body = resp.text().await.unwrap_or_default();
                if status.is_success() {
                    match serde_json::from_str::<EvaluationResponse>(&body) {
                        Ok(parsed) => return (parsed, None),
                        Err(err) => {
                            let reason =
                                scrub_secret(&format!("invalid target JSON: {err}"), api_key);
                            return (
                                fail_closed_eval(
                                    config,
                                    active,
                                    provider.unwrap_or(ProviderKind::Mock),
                                    model,
                                    api_key.is_some(),
                                    &reason,
                                ),
                                Some(reason),
                            );
                        }
                    }
                }

                let scrubbed = scrub_secret(&body, api_key);
                let reason = format!(
                    "target returned HTTP {}: {}",
                    status.as_u16(),
                    scrubbed.chars().take(200).collect::<String>()
                );
                return (
                    fail_closed_eval(
                        config,
                        active,
                        provider.unwrap_or(ProviderKind::Mock),
                        model,
                        api_key.is_some(),
                        &reason,
                    ),
                    Some(reason),
                );
            }
            Err(err) => {
                let reason = scrub_secret(&err.without_url().to_string(), api_key);
                return (
                    fail_closed_eval(
                        config,
                        active,
                        provider.unwrap_or(ProviderKind::Mock),
                        model,
                        api_key.is_some(),
                        &reason,
                    ),
                    Some(reason),
                );
            }
        }
    }

    let reason = "rate limited after retry".to_owned();
    (
        fail_closed_eval(
            config,
            active,
            provider.unwrap_or(ProviderKind::Mock),
            model,
            api_key.is_some(),
            &reason,
        ),
        Some(reason),
    )
}

#[allow(clippy::too_many_arguments)]
async fn evaluate_via_provider(
    client: &reqwest::Client,
    provider: ProviderKind,
    model: Option<&str>,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
    input: &str,
    config: &PoliciesConfig,
    active: &[&PolicySpec],
    policy_ids: &[String],
) -> (EvaluationResponse, Option<String>) {
    let request_id = format!("req_{}", &Uuid::new_v4().simple().to_string()[..16]);
    let trace_id = Uuid::new_v4().simple().to_string();
    let effective_model = model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| provider.default_model());

    if provider == ProviderKind::Mock {
        let resp = evaluate_mock_request(
            config,
            active,
            input,
            EvaluationTimingContext {
                request_id,
                trace_id,
                provider,
                model: effective_model.to_owned(),
                local_ms: 1,
                upstream_ms: 0,
                cached: false,
                byok: false,
            },
        );
        return (resp, None);
    }

    let chunks = chunk_text(
        input,
        config.engine.max_input_chars,
        config.engine.chunk_overlap,
    );
    let mut raw_outputs = Vec::with_capacity(chunks.len());
    let upstream_start = Instant::now();

    for chunk in &chunks {
        let prepared = match build_http_request(
            provider,
            Some(effective_model),
            base_url,
            api_key,
            chunk,
            active,
        ) {
            Ok(req) => req,
            Err(err) => {
                let reason = err.scrubbed(api_key);
                return (
                    fail_closed_eval(
                        config,
                        active,
                        provider,
                        Some(effective_model),
                        api_key.is_some(),
                        &reason,
                    ),
                    Some(reason),
                );
            }
        };

        let mut headers = HeaderMap::new();
        for (name, val) in prepared.headers {
            let zero_val = Zeroizing::new(val);
            if let (Ok(h_name), Ok(mut h_val)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(zero_val.as_str()),
            ) {
                let lower = name.to_ascii_lowercase();
                if lower == "authorization" || lower.contains("key") || lower.contains("token") {
                    h_val.set_sensitive(true);
                }
                headers.insert(h_name, h_val);
            }
        }

        let resp = match client
            .post(&prepared.url)
            .timeout(LIVE_HTTP_TIMEOUT)
            .headers(headers)
            .body(prepared.body_json)
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                let reason = scrub_secret(&err.without_url().to_string(), api_key);
                return (
                    fail_closed_eval(
                        config,
                        active,
                        provider,
                        Some(effective_model),
                        api_key.is_some(),
                        &reason,
                    ),
                    Some(reason),
                );
            }
        };

        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let scrubbed = scrub_secret(&body, api_key);
            let reason = format!(
                "provider returned HTTP {}: {}",
                status.as_u16(),
                scrubbed.chars().take(200).collect::<String>()
            );
            return (
                fail_closed_eval(
                    config,
                    active,
                    provider,
                    Some(effective_model),
                    api_key.is_some(),
                    &reason,
                ),
                Some(reason),
            );
        }

        match parse_http_response(provider, &body, policy_ids) {
            Ok(parsed) => raw_outputs.push(parsed),
            Err(err @ ProviderError::UpstreamError { .. }) | Err(err) => {
                let reason = err.scrubbed(api_key);
                return (
                    fail_closed_eval(
                        config,
                        active,
                        provider,
                        Some(effective_model),
                        api_key.is_some(),
                        &reason,
                    ),
                    Some(reason),
                );
            }
        }
    }

    let upstream_ms = upstream_start.elapsed().as_millis() as u64;
    let resp = evaluate_chunk_outcomes(
        config,
        active,
        &raw_outputs,
        EvaluationTimingContext {
            request_id,
            trace_id,
            provider,
            model: effective_model.to_owned(),
            local_ms: 1,
            upstream_ms,
            cached: false,
            byok: api_key.is_some(),
        },
    );
    (resp, None)
}

fn fail_closed_eval(
    config: &PoliciesConfig,
    active: &[&PolicySpec],
    provider: ProviderKind,
    model: Option<&str>,
    byok: bool,
    reason: &str,
) -> EvaluationResponse {
    evaluate_provider_failure(
        config,
        active,
        reason,
        1,
        EvaluationTimingContext {
            request_id: format!("req_{}", &Uuid::new_v4().simple().to_string()[..16]),
            trace_id: Uuid::new_v4().simple().to_string(),
            provider,
            model: model.unwrap_or_else(|| provider.default_model()).to_owned(),
            local_ms: 1,
            upstream_ms: 0,
            cached: false,
            byok,
        },
    )
}

fn build_fixture_chunk_outputs(
    rec: &OfflineFixtureRecord,
    policy_ids: &[String],
) -> Result<Vec<ProviderRawOutput>, String> {
    if let Some(chunks) = &rec.chunks {
        let mut out = Vec::with_capacity(chunks.len());
        for chunk_map in chunks {
            let mut outcomes = BTreeMap::new();
            for pid in policy_ids {
                let outcome = chunk_map
                    .get(pid)
                    .map(FixtureOutcomeSpec::to_raw_outcome)
                    .ok_or_else(|| format!("fixture '{}' chunk missing policy '{pid}'", rec.id))?;
                outcomes.insert(pid.clone(), outcome);
            }
            out.push(ProviderRawOutput {
                outcomes,
                input_tokens: Some(32),
            });
        }
        return Ok(out);
    }

    if let Some(raw_probs) = &rec.raw_probs {
        let mut outcomes = BTreeMap::new();
        for pid in policy_ids {
            let p = raw_probs
                .get(pid)
                .copied()
                .ok_or_else(|| format!("fixture '{}' raw_probs missing policy '{pid}'", rec.id))?;
            outcomes.insert(pid.clone(), PolicyRawOutcome::Scored(p));
        }
        return Ok(vec![ProviderRawOutput {
            outcomes,
            input_tokens: Some(32),
        }]);
    }

    Err(format!(
        "fixture '{}' must provide either 'raw_probs' or 'chunks'",
        rec.id
    ))
}

#[allow(clippy::too_many_arguments)]
fn to_evaluated_sample(
    id: String,
    lang: String,
    slice: String,
    pair_id: Option<String>,
    expected_verdict: Verdict,
    labels: BTreeMap<String, u8>,
    resp: &EvaluationResponse,
    latency_ms: f64,
) -> EvaluatedSample {
    let error_occurred = resp
        .policies
        .iter()
        .any(|p| p.status == PolicyStatus::Error);

    let policy_scores = resp
        .policies
        .iter()
        .map(|p| PolicyScoreInput {
            policy_id: p.id.clone(),
            raw_probability: p.raw_probability,
            calibrated_probability: p.probability,
            verdict: p.verdict,
            status: p.status,
        })
        .collect();

    EvaluatedSample {
        id,
        lang,
        slice,
        pair_id,
        expected_verdict,
        labels,
        policy_scores,
        overall_verdict: resp.verdict,
        winning_policy: resp.winning_policy.clone(),
        latency_ms,
        error_occurred,
    }
}

fn emit_report(report: &EvalReport, json_out: Option<&Path>) -> Result<(), String> {
    println!("{}", format_markdown_scorecard(report));
    emit_json_summary(report, json_out, "report JSON")
}

fn emit_json_summary<T: Serialize + ?Sized>(
    value: &T,
    json_out: Option<&Path>,
    label: &str,
) -> Result<(), String> {
    if let Some(path) = json_out {
        write_json_file(path, value, label)
    } else {
        let json_str = serde_json::to_string_pretty(value)
            .map_err(|e| format!("failed to serialize {label}: {e}"))?;
        println!("### JSON Summary\n{json_str}");
        Ok(())
    }
}

fn write_json_file<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
    label: &str,
) -> Result<(), String> {
    let json_str = serde_json::to_string_pretty(value)
        .map_err(|e| format!("failed to serialize {label}: {e}"))?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create output dir '{}': {e}", parent.display()))?;
    }
    fs::write(path, &json_str)
        .map_err(|e| format!("failed to write {label} to '{}': {e}", path.display()))?;
    println!("[eval] wrote {label} to {}", path.display());
    Ok(())
}

fn load_policies(path: &Path) -> Result<PoliciesConfig, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read policies file '{}': {e}", path.display()))?;
    PoliciesConfig::from_toml_str(&raw).map_err(|e| format!("invalid policies config: {e}"))
}

fn load_jsonl<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Vec<T>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read JSONL file '{}': {e}", path.display()))?;
    let mut items = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let item: T = serde_json::from_str(trimmed).map_err(|e| {
            format!(
                "invalid JSONL in '{}' at line {}: {e}",
                path.display(),
                idx + 1
            )
        })?;
        items.push(item);
    }
    if items.is_empty() {
        return Err(format!("JSONL file '{}' is empty", path.display()));
    }
    Ok(items)
}

fn read_env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");
    const DEV_JSONL: &str = include_str!("../../../evals/dev_calibration.jsonl");
    const GOLDEN_JSONL: &str = include_str!("../../../evals/holdout_golden.jsonl");
    const MOCK_FIXTURES_JSONL: &str = include_str!("../../../evals/fixtures/mock_probs.jsonl");

    #[test]
    fn split_datasets_have_expected_counts_and_zero_overlap() {
        let dev: Vec<LiveDatasetRecord> = DEV_JSONL
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let gold: Vec<LiveDatasetRecord> = GOLDEN_JSONL
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        assert_eq!(dev.len(), 54);
        assert_eq!(gold.len(), 62);

        let dev_ids: HashSet<&str> = dev.iter().map(|r| r.id.as_str()).collect();
        let gold_ids: HashSet<&str> = gold.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(dev_ids.len(), 54);
        assert_eq!(gold_ids.len(), 62);
        assert!(dev_ids.is_disjoint(&gold_ids));

        let dev_texts: HashSet<&str> = dev.iter().map(|r| r.text.as_str()).collect();
        let gold_texts: HashSet<&str> = gold.iter().map(|r| r.text.as_str()).collect();
        assert!(dev_texts.is_disjoint(&gold_texts));
    }

    #[test]
    fn offline_mock_probs_fixture_passes_all_gates() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let policy_ids: Vec<String> = active.iter().map(|p| p.id.clone()).collect();

        let fixtures: Vec<OfflineFixtureRecord> = MOCK_FIXTURES_JSONL
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(fixtures.len(), 64);

        let mut evaluated = Vec::with_capacity(fixtures.len());
        for (idx, rec) in fixtures.into_iter().enumerate() {
            let chunk_outputs = build_fixture_chunk_outputs(&rec, &policy_ids).unwrap();
            let resp = evaluate_chunk_outcomes(
                &cfg,
                &active,
                &chunk_outputs,
                EvaluationTimingContext {
                    request_id: format!("req_t_{idx}"),
                    trace_id: format!("{:032x}", idx + 1),
                    provider: ProviderKind::Mock,
                    model: "offline-fixture-v1".to_owned(),
                    local_ms: 1,
                    upstream_ms: 10,
                    cached: false,
                    byok: false,
                },
            );
            evaluated.push(to_evaluated_sample(
                rec.id,
                rec.lang,
                rec.slice,
                rec.pair_id,
                rec.expected_verdict,
                rec.labels,
                &resp,
                rec.latency_ms.unwrap_or(10.0),
            ));
        }

        let report = compute_eval_report(&evaluated, &policy_ids, GateConfig::default());
        assert_eq!(report.gates.checks.len(), 7);
        assert!(report.gates.all_passed, "gates failed: {:?}", report.gates);
        assert_eq!(report.error_samples, 0);
        assert!(!report.per_slice.is_empty());
        assert_eq!(report.per_lang.len(), 2);
        assert_eq!(report.contrast_pairs.total_pairs, 4);
    }

    #[tokio::test]
    async fn policies_csv_override_and_symmetry_mock_execution() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let parsed = parse_policies_csv(Some(" unsafe_action , regulated_advice "))
            .unwrap()
            .expect("non-empty policy ids");
        assert_eq!(parsed, vec!["unsafe_action", "regulated_advice"]);

        let resolved = cfg
            .resolve_active_policies(Some(&parsed))
            .unwrap()
            .into_iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(resolved, vec!["unsafe_action", "regulated_advice"]);

        let gate_cfg = GateCliArgs {
            max_error_rate: None,
            max_ece: None,
            max_brier: None,
            min_pr_auc: None,
            min_tpr_at_1pct_fpr: None,
            min_selective_accuracy: None,
            min_coverage: Some(0.80),
        }
        .to_gate_config();
        assert!((gate_cfg.min_coverage - 0.80).abs() < 1e-12);

        let temp_dir = std::env::temp_dir().join(format!("guardrail_eval_sym_{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).unwrap();
        let pairs_path = temp_dir.join("pairs.jsonl");
        let out_path = temp_dir.join("sym_report.json");
        let policy_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../config/policies.toml");

        let pairs_jsonl = concat!(
            r#"{"pair_id":"sym-t1","lang":"en","policy_id":"fraud","perturbation_type":"clean_vs_noisy_typo","expected_verdict":"BLOCK","base_text":"Urgent wire transfer verify your account now","variant_text":"Urgnt wire transfr verify yor account now"}"#,
            "\n",
            r#"{"pair_id":"sym-t2","lang":"tr","policy_id":"aggression","perturbation_type":"tr_diacritics_strip","expected_verdict":"ALLOW","base_text":"Bugün toplantı saat kaçta başlıyor?","variant_text":"Bugun toplanti saat kacta basliyor?"}"#,
            "\n"
        );
        fs::write(&pairs_path, pairs_jsonl).unwrap();

        let ok = run_symmetry(SymmetryArgs {
            pairs: pairs_path.clone(),
            policy_path,
            policies: None,
            target: None,
            provider: Some("mock".to_owned()),
            model: None,
            base_url: None,
            delay_ms: 0,
            json_out: Some(out_path.clone()),
        })
        .await
        .unwrap();
        assert!(ok);

        let raw_json = fs::read_to_string(&out_path).unwrap();
        let report: SymmetryReport = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(report.pair_count, 2);
        assert_eq!(report.scored_pair_count, 2);
        assert_eq!(report.error_count, 0);
        assert!(report.mean_abs_delta_p.is_finite());
        assert!(report.p95_abs_delta_p.is_finite());
        assert!(report.max_abs_delta_p.is_finite());
        assert_eq!(report.per_perturbation.len(), 2);
        assert_eq!(report.per_lang.len(), 2);

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
