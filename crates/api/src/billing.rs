#![forbid(unsafe_code)]
//! Tenant-scoped billing administration and authenticated Stripe webhooks.
use super::{
    billing_backend::RepoError,
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::billing::{self, BillingPlan, UsageEvent};
use hmac::{Hmac, Mac};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/billing/plans/{id}", put(put_plan))
        .route(
            "/v1/billing/resellers/{id}/subscription",
            get(get_subscription).put(subscribe),
        )
        .route("/v1/billing/resellers/{id}/usage", post(usage))
        .route("/v1/billing/resellers/{id}/sample", post(sample))
        .route("/v1/billing/resellers/{id}/invoices", post(invoice))
        .route("/v1/billing/resellers/{id}/audit", get(audit))
        .route("/v1/billing/invoices/{id}", get(get_invoice))
        .route("/v1/billing/invoices/{id}/download/{format}", get(download))
        .route("/v1/billing/webhooks/stripe", post(stripe))
        .layer(DefaultBodyLimit::max(64 * 1024))
}
fn error(code: &'static str, message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail { code, message },
    }
}
fn map_error(e: RepoError) -> ErrorResponse {
    match e {
        RepoError::Invalid => error("bad_request", "Invalid billing input"),
        RepoError::NotFound => error("not_found", "Billing resource not found"),
        RepoError::Conflict => error("conflict", "Billing conflict"),
        _ => node_jobs::internal_error(),
    }
}
async fn auth(
    state: &AppState,
    headers: &HeaderMap,
    manage: bool,
) -> Result<(Uuid, String, bool), ErrorResponse> {
    let context = website_authorization_context(state, headers).await?;
    require_website_permission(
        &context,
        if manage {
            Permission::TenantManageUsers
        } else {
            Permission::TenantRead
        },
        None,
    )?;
    let actor = context
        .user_id
        .map(|id| id.to_string())
        .unwrap_or_else(|| "admin-token".into());
    Ok((context.tenant_id.to_uuid(), actor, context.is_admin_token))
}
fn id(raw: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(raw)
        .ok()
        .filter(|u| !u.is_nil())
        .ok_or_else(|| error("bad_request", "Invalid identifier"))
}
async fn put_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
    Json(plan): Json<BillingPlan>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, actor, _) = auth(&state, &headers, true).await?;
    if plan.id != id(&raw)? {
        return Err(error("bad_request", "Plan ID mismatch"));
    }
    let saved = plan.clone();
    state
        .with_billing(move |store| {
            store.put_billing_plan(tenant, &saved, &actor, Utc::now().timestamp())
        })
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"plan":plan})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subscribe {
    plan_id: Uuid,
}
async fn subscribe(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
    Json(req): Json<Subscribe>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, actor, _) = auth(&state, &headers, true).await?;
    let reseller = id(&raw)?;
    let subscription = state
        .with_billing(move |store| {
            store.subscribe_billing(
                tenant,
                reseller,
                req.plan_id,
                &actor,
                Utc::now().timestamp(),
            )?;
            store.billing_subscription(tenant, reseller)
        })
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"subscription": subscription})))
}
async fn get_subscription(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, _, _) = auth(&state, &headers, false).await?;
    let reseller = id(&raw)?;
    let record = state
        .with_billing(move |store| store.billing_subscription(tenant, reseller))
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"subscription":record})))
}
async fn usage(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
    Json(event): Json<UsageEvent>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, actor, platform) = auth(&state, &headers, true).await?;
    if !platform {
        return Err(error("forbidden", "Trusted metering identity required"));
    }
    let reseller = id(&raw)?;
    let created = state
        .with_billing(move |store| {
            store.record_billing_usage(tenant, reseller, &event, &actor, Utc::now().timestamp())
        })
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"created":created})))
}
async fn sample(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, actor, platform) = auth(&state, &headers, true).await?;
    if !platform {
        return Err(error("forbidden", "Trusted metering identity required"));
    }
    let reseller = id(&raw)?;
    state
        .with_billing(move |store| {
            store.sample_billing_usage(tenant, reseller, Utc::now().timestamp(), &actor)
        })
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"status":"sampled"})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Period {
    start: i64,
    end: i64,
}
async fn invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
    Json(period): Json<Period>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, actor, _) = auth(&state, &headers, true).await?;
    let reseller = id(&raw)?;
    let invoice = state
        .with_billing(move |store| {
            store.generate_billing_invoice(
                tenant,
                reseller,
                period.start,
                period.end,
                &actor,
                Utc::now().timestamp(),
            )
        })
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"invoice":invoice})))
}
async fn get_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, _, _) = auth(&state, &headers, false).await?;
    let resource = id(&raw)?;
    let invoice = state
        .with_billing(move |store| store.billing_invoice(tenant, resource))
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"invoice":invoice})))
}
async fn audit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let (tenant, _, _) = auth(&state, &headers, true).await?;
    let resource = id(&raw)?;
    let entries = state
        .with_billing(move |store| store.billing_audit_entries(tenant, resource))
        .await
        .map_err(map_error)?;
    Ok(Json(json!({"audit":entries})))
}
async fn download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((raw, format)): Path<(String, String)>,
) -> Result<Response, ErrorResponse> {
    let (tenant, _, _) = auth(&state, &headers, false).await?;
    let resource = id(&raw)?;
    let invoice = state
        .with_billing(move |store| store.billing_invoice(tenant, resource))
        .await
        .map_err(map_error)?;
    let (mime, bytes) = match format.as_str() {
        "pdf" => ("application/pdf", billing::invoice_pdf(&invoice)),
        "csv" => (
            "text/csv; charset=utf-8",
            billing::invoice_csv(&invoice).into_bytes(),
        ),
        _ => return Err(error("bad_request", "Expected pdf or csv")),
    };
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}

fn valid_signature(body: &[u8], signature: &str, secret: &[u8], now: i64) -> bool {
    if secret.len() < 32 || signature.len() > 2048 || now < 0 {
        return false;
    }
    let mut timestamp = None;
    let mut signatures = Vec::new();
    for field in signature.split(',') {
        let Some((key, value)) = field.trim().split_once('=') else {
            return false;
        };
        match key {
            "t" => {
                if timestamp.is_some() {
                    return false;
                }
                timestamp = value.parse::<i64>().ok();
            }
            "v1" if signatures.len() < 8 => {
                if let Ok(bytes) = hex::decode(value) {
                    signatures.push(bytes);
                }
            }
            _ => {}
        }
    }
    let Some(timestamp) = timestamp else {
        return false;
    };
    if timestamp < 0 || timestamp.abs_diff(now) > 300 {
        return false;
    }
    let mut mac = match Hmac::<Sha256>::new_from_slice(secret) {
        Ok(m) => m,
        Err(_) => return false,
    };
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    signatures
        .iter()
        .any(|sig| mac.clone().verify_slice(sig).is_ok())
}
#[derive(Deserialize)]
struct StripeEvent {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    data: Value,
}
#[derive(Deserialize)]
struct StripeData {
    object: StripeInvoice,
}
#[derive(Deserialize)]
struct StripeInvoice {
    amount_due: u64,
    currency: String,
    metadata: std::collections::BTreeMap<String, String>,
}
async fn stripe(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let secret = std::env::var("FUSIONPANEL_STRIPE_WEBHOOK_SECRET")
        .map_err(|_| error("service_unavailable", "Payment webhook not configured"))?;
    process_stripe(
        state,
        headers,
        body,
        secret.as_bytes(),
        Utc::now().timestamp(),
    )
    .await
}

async fn process_stripe(
    state: AppState,
    headers: HeaderMap,
    body: Bytes,
    secret: &[u8],
    now: i64,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !valid_signature(&body, signature, secret, now) {
        return Err(error("unauthorized", "Invalid webhook signature"));
    }
    let event: StripeEvent = serde_json::from_slice(&body)
        .map_err(|_| error("bad_request", "Invalid webhook payload"))?;
    let paid = match event.kind.as_str() {
        "invoice.paid" => true,
        "invoice.payment_failed" => false,
        _ => return Ok((StatusCode::OK, Json(json!({"ignored":true})))),
    };
    let data: StripeData = serde_json::from_value(event.data)
        .map_err(|_| error("bad_request", "Invalid invoice webhook"))?;
    let invoice = data
        .object
        .metadata
        .get("fusionpanel_invoice_id")
        .ok_or_else(|| error("bad_request", "Missing invoice metadata"))?;
    let invoice = id(invoice)?;
    let digest = hex::encode(Sha256::digest(&body));
    let created = state
        .with_billing(move |store| {
            store.apply_billing_payment(
                &event.id,
                &digest,
                invoice,
                data.object.amount_due,
                &data.object.currency.to_ascii_uppercase(),
                paid,
                now,
            )
        })
        .await
        .map_err(map_error)?;
    Ok((StatusCode::OK, Json(json!({"applied":created}))))
}

pub(super) fn spawn_reconciliation(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        let mut cursor = String::new();
        loop {
            interval.tick().await;
            let previous = cursor.clone();
            let sampled = state
                .with_billing(move |store| {
                    let targets = store.billing_sample_targets(&previous)?;
                    let now = Utc::now().timestamp();
                    let mut last = String::new();
                    for (tenant, reseller) in targets {
                        if store
                            .sample_billing_usage(tenant, reseller, now, "billing-sampler")
                            .is_err()
                        {
                            return Err(RepoError::Unavailable);
                        }
                        last = format!("{tenant}:{reseller}");
                    }
                    Ok(last)
                })
                .await;
            match sampled {
                Ok(last) => cursor = last,
                Err(_) => eprintln!("Billing usage sample failed; retrying on next pass"),
            }
            if state
                .with_billing(|store| store.reconcile_due_billing(Utc::now().timestamp()))
                .await
                .is_err()
            {
                eprintln!("Billing reconciliation failed; retrying on next interval");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_reject_tampering_and_expiration() {
        let secret = b"01234567890123456789012345678901";
        let mut mac = Hmac::<Sha256>::new_from_slice(secret).unwrap();
        mac.update(b"1000.");
        mac.update(b"{}");
        let signature = format!("t=1000,v1={}", hex::encode(mac.finalize().into_bytes()));
        assert!(valid_signature(b"{}", &signature, secret, 1001));
        assert!(!valid_signature(b"{ }", &signature, secret, 1001));
        assert!(!valid_signature(b"{}", &signature, secret, 1301));
    }
}

#[cfg(test)]
#[path = "billing_tests.rs"]
mod cycle_tests;
