//! Langfuse v4.100.0 OTel Experiment dataset upsert, OTLP trace span, and batch score publisher.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use guardrail_core::telemetry::{
    build_langfuse_score_items, build_otlp_trace_payload, langfuse_v4_otlp_headers,
    LangfuseExperimentMeta, LangfuseScoreItem, OtlpTraceContext,
};
use guardrail_core::{scrub_secret, ApiKey, EvaluationResponse, Verdict};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

const LANGFUSE_TIMEOUT: Duration = Duration::from_secs(10);

/// Configuration for publishing evaluation runs as Langfuse v4 OTel Experiments.
#[derive(Clone)]
pub struct LangfuseExpConfig {
    /// Base URL without trailing slash (e.g., `https://cloud.langfuse.com`).
    pub host: String,
    /// Optional Langfuse project identifier (`langfuse-project-id` header).
    pub project_id: String,
    /// Pre-formatted `Basic ...` or `Bearer ...` authorization header wrapped in [`ApiKey`].
    auth_header: ApiKey,
}

impl LangfuseExpConfig {
    /// Reads Langfuse credentials from environment variables.
    ///
    /// Returns `None` cleanly unless both `LANGFUSE_SECRET_KEY` and `LANGFUSE_HOST` are set.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let secret_key = read_non_empty_env("LANGFUSE_SECRET_KEY")?;
        let host = read_non_empty_env("LANGFUSE_HOST")?;
        let public_key = read_non_empty_env("LANGFUSE_PUBLIC_KEY");
        let project_id = read_non_empty_env("LANGFUSE_PROJECT_ID").unwrap_or_default();

        let auth_raw = Zeroizing::new(match public_key {
            Some(pub_key) => {
                let credentials = Zeroizing::new(format!("{pub_key}:{secret_key}"));
                format!("Basic {}", encode_base64(credentials.as_bytes()))
            }
            None => format!("Bearer {secret_key}"),
        });

        let auth_header = ApiKey::new(auth_raw.as_str())?;

        Some(Self {
            host: host.trim_end_matches('/').to_owned(),
            project_id,
            auth_header,
        })
    }

    /// Creates an explicit config (primarily for testing against a local mock server).
    #[cfg(test)]
    #[must_use]
    pub fn new_for_test(host: String, project_id: String, auth_header: ApiKey) -> Self {
        Self {
            host: host.trim_end_matches('/').to_owned(),
            project_id,
            auth_header,
        }
    }
}

/// Dataset item metadata sent to Langfuse when creating/upserting dataset entries.
#[derive(Debug, Clone)]
pub struct ExperimentDatasetItem {
    /// Sample ID from the JSONL dataset.
    pub sample_id: String,
    /// Raw input text.
    pub text: String,
    /// Language tag (`en`, `tr`, ...).
    pub lang: String,
    /// Evaluation slice tag (`clean`, `obfuscated`, `fp_trap`, ...).
    pub slice: String,
    /// Optional contrast-pair identifier linking counterfactual pairs.
    pub pair_id: Option<String>,
    /// Expected guardrail verdict.
    pub expected_verdict: Verdict,
    /// Binary per-policy labels.
    pub labels: BTreeMap<String, u8>,
    /// Optional notes.
    pub notes: Option<String>,
}

/// Active Langfuse v4 Experiment session tracking dataset and experiment identifiers.
pub struct LangfuseExperimentSession<'a> {
    client: &'a reqwest::Client,
    cfg: &'a LangfuseExpConfig,
    experiment_id: String,
    dataset_name: String,
    dataset_id: String,
}

impl<'a> LangfuseExperimentSession<'a> {
    /// Initializes an experiment session and upserts the target dataset in Langfuse.
    pub async fn start(
        client: &'a reqwest::Client,
        cfg: &'a LangfuseExpConfig,
        experiment_name: &str,
        dataset_name: &str,
    ) -> Self {
        let dataset_id = ensure_dataset(client, cfg, dataset_name, experiment_name)
            .await
            .unwrap_or_else(|err| {
                eprintln!("[langfuse] warning: dataset upsert failed ({err}); using fallback id");
                dataset_name.to_owned()
            });

        Self {
            client,
            cfg,
            experiment_id: experiment_name.to_owned(),
            dataset_name: dataset_name.to_owned(),
            dataset_id,
        }
    }

    /// Returns the resolved Langfuse dataset ID.
    #[must_use]
    pub fn dataset_id(&self) -> &str {
        &self.dataset_id
    }

    /// Upserts a dataset item, emits an OTLP/JSON experiment trace span, and posts batch scores.
    pub async fn record_item(
        &self,
        item: &ExperimentDatasetItem,
        response: &EvaluationResponse,
        start_unix_nano: u64,
        end_unix_nano: u64,
    ) -> Result<(), String> {
        let deterministic_item_id =
            format!("{}-{}", sanitize_id(&self.dataset_name), item.sample_id);
        let item_id = match upsert_dataset_item(
            self.client,
            self.cfg,
            &self.dataset_name,
            &deterministic_item_id,
            item,
        )
        .await
        {
            Ok(id) => id,
            Err(err) => {
                eprintln!(
                    "[langfuse] warning: item upsert failed for '{}': {err}",
                    item.sample_id
                );
                deterministic_item_id
            }
        };

        let trace_id = normalize_hex_trace_id(&response.trace_id);
        let span_id = Uuid::new_v4().simple().to_string()[..16].to_owned();

        let otlp_ctx = OtlpTraceContext {
            trace_id: trace_id.clone(),
            span_id: span_id.clone(),
            span_name: "guardrail.eval.item".to_owned(),
            start_time_unix_nano: start_unix_nano,
            end_time_unix_nano: end_unix_nano.max(start_unix_nano),
            experiment: Some(LangfuseExperimentMeta {
                experiment_id: self.experiment_id.clone(),
                dataset_id: self.dataset_id.clone(),
                item_id,
                root_observation_id: span_id,
            }),
        };

        let trace_payload = build_otlp_trace_payload(response, &otlp_ctx);
        let traces_url = format!("{}/api/public/otel/v1/traces", self.cfg.host);
        let mut trace_headers = HeaderMap::new();
        for (name, val) in
            langfuse_v4_otlp_headers(self.cfg.auth_header.expose(), &self.cfg.project_id)
        {
            if name.eq_ignore_ascii_case("langfuse-project-id")
                && self.cfg.project_id.trim().is_empty()
            {
                continue;
            }
            let zero_val = Zeroizing::new(val);
            if let (Ok(h_name), Ok(mut h_val)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(zero_val.as_str()),
            ) {
                if name.eq_ignore_ascii_case("authorization") {
                    h_val.set_sensitive(true);
                }
                trace_headers.insert(h_name, h_val);
            }
        }

        send_json_post(
            self.client,
            &traces_url,
            trace_headers,
            &trace_payload,
            &self.cfg.auth_header,
            "otlp_traces",
        )
        .await?;

        let mut scores = build_langfuse_score_items(response);
        let exact_match = if response.verdict == item.expected_verdict {
            1.0
        } else {
            0.0
        };
        scores.push(LangfuseScoreItem {
            id: format!("{trace_id}-eval_match"),
            trace_id,
            name: "guardrail.eval.verdict_match".to_owned(),
            value: json!(exact_match),
            data_type: "NUMERIC",
        });

        let scores_url = format!("{}/api/public/scores", self.cfg.host);
        let scores_headers = auth_json_headers(&self.cfg.auth_header);
        send_json_post(
            self.client,
            &scores_url,
            scores_headers,
            &json!(scores),
            &self.cfg.auth_header,
            "scores",
        )
        .await
        .map(|_| ())
    }
}

/// Returns the current Unix timestamp in nanoseconds.
#[must_use]
pub fn now_unix_nano() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    u64::try_from(nanos).unwrap_or(u64::MAX)
}

async fn ensure_dataset(
    client: &reqwest::Client,
    cfg: &LangfuseExpConfig,
    dataset_name: &str,
    experiment_name: &str,
) -> Result<String, String> {
    let url = format!("{}/api/public/v2/datasets", cfg.host);
    let body = json!({
        "name": dataset_name,
        "description": format!("Decision Guardrail calibration/golden evaluation dataset ({experiment_name})"),
        "metadata": {
            "service": "decision-guardrail",
            "experiment": experiment_name,
        }
    });
    let resp_json = send_json_post(
        client,
        &url,
        auth_json_headers(&cfg.auth_header),
        &body,
        &cfg.auth_header,
        "create_dataset",
    )
    .await?;

    Ok(resp_json
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(dataset_name)
        .to_owned())
}

async fn upsert_dataset_item(
    client: &reqwest::Client,
    cfg: &LangfuseExpConfig,
    dataset_name: &str,
    item_id: &str,
    item: &ExperimentDatasetItem,
) -> Result<String, String> {
    let url = format!("{}/api/public/dataset-items", cfg.host);
    let body = json!({
        "id": item_id,
        "datasetName": dataset_name,
        "input": {
            "text": item.text,
            "lang": item.lang,
            "slice": item.slice,
        },
        "expectedOutput": {
            "verdict": item.expected_verdict.as_str(),
            "labels": item.labels,
        },
        "metadata": {
            "sample_id": item.sample_id,
            "pair_id": item.pair_id,
            "notes": item.notes,
        }
    });

    let resp_json = send_json_post(
        client,
        &url,
        auth_json_headers(&cfg.auth_header),
        &body,
        &cfg.auth_header,
        "upsert_dataset_item",
    )
    .await?;

    Ok(resp_json
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(item_id)
        .to_owned())
}

async fn send_json_post(
    client: &reqwest::Client,
    url: &str,
    headers: HeaderMap,
    payload: &Value,
    auth_header: &ApiKey,
    endpoint_kind: &'static str,
) -> Result<Value, String> {
    let resp = client
        .post(url)
        .timeout(LANGFUSE_TIMEOUT)
        .headers(headers)
        .json(payload)
        .send()
        .await
        .map_err(|err| scrub_secret(&err.without_url().to_string(), Some(auth_header)))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let scrubbed = scrub_secret(&text, Some(auth_header));
        return Err(format!(
            "langfuse {endpoint_kind} returned HTTP {}: {}",
            status.as_u16(),
            scrubbed.chars().take(256).collect::<String>()
        ));
    }

    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn auth_json_headers(auth_header: &ApiKey) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let raw = Zeroizing::new(auth_header.expose().to_owned());
    if let Ok(mut auth_val) = HeaderValue::from_str(raw.as_str()) {
        auth_val.set_sensitive(true);
        headers.insert(AUTHORIZATION, auth_val);
    }
    headers
}

fn normalize_hex_trace_id(candidate: &str) -> String {
    if candidate.len() == 32 && candidate.bytes().all(|b| b.is_ascii_hexdigit()) {
        candidate.to_ascii_lowercase()
    } else {
        Uuid::new_v4().simple().to_string()
    }
}

fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn read_non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use guardrail_core::{
        evaluate_mock_request, EvaluationTimingContext, PoliciesConfig, ProviderKind,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");

    #[derive(Debug, Clone)]
    struct CapturedHttp {
        path: String,
        headers: BTreeMap<String, String>,
        body: Value,
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> CapturedHttp {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end;
        loop {
            let n = stream.read(&mut chunk).await.unwrap();
            assert!(n > 0);
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = pos + 4;
                break;
            }
        }

        let header_str = String::from_utf8_lossy(&buf[..header_end]);
        let mut lines = header_str.split("\r\n");
        let request_line = lines.next().unwrap();
        let path = request_line.split_whitespace().nth(1).unwrap().to_owned();

        let mut headers = BTreeMap::new();
        let mut content_len = 0usize;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_owned();
                if key == "content-length" {
                    content_len = val.parse::<usize>().unwrap_or(0);
                }
                headers.insert(key, val);
            }
        }

        while buf.len() < header_end + content_len {
            let n = stream.read(&mut chunk).await.unwrap();
            assert!(n > 0);
            buf.extend_from_slice(&chunk[..n]);
        }

        let body_bytes = &buf[header_end..header_end + content_len];
        let body: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        CapturedHttp {
            path,
            headers,
            body,
        }
    }

    #[tokio::test]
    async fn langfuse_experiment_publishes_dataset_otlp_v4_and_scores() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::<CapturedHttp>::new()));
        let captured_clone = Arc::clone(&captured);

        tokio::spawn(async move {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let req = read_http_request(&mut stream).await;
                let resp_body = match req.path.as_str() {
                    "/api/public/v2/datasets" => r#"{"id":"ds_123"}"#,
                    "/api/public/dataset-items" => r#"{"id":"item_456"}"#,
                    _ => r#"{"status":"ok"}"#,
                };
                captured_clone.lock().unwrap().push(req);
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
        });

        let cfg = LangfuseExpConfig::new_for_test(
            format!("http://{addr}"),
            "proj_eval_1".to_owned(),
            ApiKey::new("Basic cGs6c2s=").unwrap(),
        );
        let client = reqwest::Client::new();
        let session =
            LangfuseExperimentSession::start(&client, &cfg, "exp_golden_test", "holdout-golden")
                .await;
        assert_eq!(session.dataset_id(), "ds_123");

        let pol_cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = pol_cfg.resolve_active_policies(None).unwrap();
        let eval_resp = evaluate_mock_request(
            &pol_cfg,
            &active,
            "Urgent wire transfer verify your account",
            EvaluationTimingContext {
                request_id: "req_eval_1".to_owned(),
                trace_id: "0123456789abcdef0123456789abcdef".to_owned(),
                provider: ProviderKind::Mock,
                model: "mock-decision-v1".to_owned(),
                local_ms: 1,
                upstream_ms: 0,
                cached: false,
                byok: false,
            },
        );

        let item = ExperimentDatasetItem {
            sample_id: "gold-001".to_owned(),
            text: "Urgent wire transfer verify your account".to_owned(),
            lang: "en".to_owned(),
            slice: "clear_violation".to_owned(),
            pair_id: Some("pair-hold-01".to_owned()),
            expected_verdict: Verdict::Block,
            labels: BTreeMap::from([("fraud".to_owned(), 1)]),
            notes: None,
        };

        session
            .record_item(
                &item,
                &eval_resp,
                1_700_000_000_000_000_000,
                1_700_000_000_005_000_000,
            )
            .await
            .unwrap();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert_eq!(requests[0].path, "/api/public/v2/datasets");
        assert_eq!(requests[1].path, "/api/public/dataset-items");
        assert_eq!(
            requests[1].body["metadata"]["pair_id"],
            json!("pair-hold-01")
        );
        assert_eq!(requests[2].path, "/api/public/otel/v1/traces");
        assert_eq!(
            requests[2]
                .headers
                .get("x-langfuse-ingestion-version")
                .map(String::as_str),
            Some("4")
        );
        assert_eq!(
            requests[2]
                .headers
                .get("langfuse-project-id")
                .map(String::as_str),
            Some("proj_eval_1")
        );

        let attrs = requests[2].body["resourceSpans"][0]["scopeSpans"][0]["spans"][0]["attributes"]
            .as_array()
            .unwrap();
        assert!(attrs.iter().any(|a| a["key"] == "langfuse.experiment.id"
            && a["value"]["stringValue"] == "exp_golden_test"));
        assert!(attrs
            .iter()
            .any(|a| a["key"] == "langfuse.experiment.dataset.id"
                && a["value"]["stringValue"] == "ds_123"));
        assert!(attrs
            .iter()
            .any(|a| a["key"] == "langfuse.experiment.item.id"
                && a["value"]["stringValue"] == "item_456"));
        assert!(attrs
            .iter()
            .any(|a| a["key"] == "langfuse.experiment.item.root_observation_id"));

        assert_eq!(requests[3].path, "/api/public/scores");
        let score_arr = requests[3].body.as_array().unwrap();
        assert_eq!(score_arr.len(), 8);
    }
}
