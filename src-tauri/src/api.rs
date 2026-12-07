//! The local HTTP API Tracket calls, on 127.0.0.1 only, behind the bearer token.
//! The endpoints follow docs/ARCHITECTURE.md.

use std::sync::Arc;

use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::engine::StartRun;
use crate::error::AppError;
use crate::{token, workflow, Ctx};

pub const DEFAULT_PORT: u16 = 47821;

/// `SPROCKET_PORT` overrides the port, so a development build can run next to an installed one.
pub fn address() -> String {
    let port = std::env::var("SPROCKET_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    format!("127.0.0.1:{port}")
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Engine errors as HTTP: what the caller did wrong is a 4xx, the rest a 500.
fn from_app(e: AppError) -> Response {
    let status = match e.kind {
        "notFound" => StatusCode::NOT_FOUND,
        "invalid" => StatusCode::BAD_REQUEST,
        "busy" | "conflict" => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(json!({ "error": e.message, "kind": e.kind }))).into_response()
}

fn respond<T: serde::Serialize>(result: crate::error::Result<T>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(e) => from_app(e),
    }
}

async fn require_token(State(ctx): State<Arc<Ctx>>, request: Request, next: Next) -> Response {
    let given = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let (method, path) = (request.method().to_string(), request.uri().path().to_string());
    let user_agent = request.headers().get("user-agent").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let response = match given {
        Some(given) if token::matches(&ctx.token, given) => match crate::settings::refused(&ctx.settings.get(), &user_agent) {
            // Settings › Local API: that app is turned off. It hides its Sprocket features, as when Sprocket isn't running
            Some(app) => error(StatusCode::FORBIDDEN, &format!("Sprocket is set to refuse {app}: turn it on again in Sprocket's Settings › Local API")),
            None => next.run(request).await,
        },
        _ => error(StatusCode::UNAUTHORIZED, "Missing or wrong token"),
    };
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default();
    ctx.record_call(crate::ApiCall { at, method, path, status: response.status().as_u16() });
    response
}

async fn health(State(ctx): State<Arc<Ctx>>) -> Json<serde_json::Value> {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "host": ctx.host.state(),
    }))
}

#[derive(Deserialize)]
struct WorkflowsQuery {
    offered: Option<bool>,
    /// `pr`: the workflows offered on pull requests (LeafDiff), instead of those offered in Tracket
    #[serde(rename = "for")]
    for_: Option<String>,
}

async fn workflows(State(ctx): State<Arc<Ctx>>, Query(q): Query<WorkflowsQuery>) -> Response {
    let for_prs = match q.for_.as_deref() {
        None => false,
        Some("pr") => true,
        Some(other) => return error(StatusCode::BAD_REQUEST, &format!("`for` is `pr`, not `{other}`")),
    };
    match workflow::load_all(&ctx.workflows_dir) {
        Ok(list) => {
            let items: Vec<_> = list
                .workflows
                .into_iter()
                .filter(|w| {
                    if for_prs {
                        w.offer_for_pull_requests
                    } else {
                        // A workflow that runs requests is what Tracket's "Ask an agent" starts, so it is offered too
                        !q.offered.unwrap_or(false) || w.offered_in_tracket()
                    }
                })
                .map(|w| {
                    json!({
                        "id": w.id,
                        "name": w.name,
                        "description": w.description,
                        "forRequests": w.for_requests,
                        "offerForPullRequests": w.offer_for_pull_requests,
                    })
                })
                .collect();
            Json(json!({ "workflows": items })).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct RunsQuery {
    ticket: Option<String>,
    /// A pull request's runs, by its key: `owner/name#412` (encoded `owner%2Fname%23412`)
    pr: Option<String>,
}

/// A quick read-only question to an agent, outside any run: 201 with it, still being answered.
async fn ask_question(State(ctx): State<Arc<Ctx>>, Json(q): Json<crate::engine::NewQuestion>) -> Response {
    match ctx.engine.ask(q) {
        Ok(q) => (StatusCode::CREATED, Json(q)).into_response(),
        Err(e) => from_app(e),
    }
}

async fn question(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>) -> Response {
    respond(ctx.engine.question(&id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FollowUp {
    question: String,
}

async fn follow_up(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Json(f): Json<FollowUp>) -> Response {
    respond(ctx.engine.follow_up(&id, &f.question))
}

async fn cancel_question(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>) -> Response {
    respond(ctx.engine.cancel_question(&id))
}

async fn list_runs(State(ctx): State<Arc<Ctx>>, Query(q): Query<RunsQuery>) -> Response {
    match (q.ticket.as_deref(), q.pr.as_deref()) {
        (Some(_), Some(_)) => error(StatusCode::BAD_REQUEST, "Ask for a ticket's runs or a pull request's, not both"),
        (_, Some(pr)) => respond(ctx.engine.pull_request_runs(pr)),
        (ticket, None) => respond(ctx.engine.runs(ticket)),
    }
}

async fn tickets(State(ctx): State<Arc<Ctx>>) -> Response {
    respond(ctx.engine.tickets().map(|tickets| json!({ "tickets": tickets })))
}

/// Brings Sprocket's window up on the run, for Tracket's "Open run".
async fn show_run(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>) -> Response {
    if let Err(e) = ctx.engine.run(&id) {
        return from_app(e);
    }
    crate::tray::show_main(&ctx.app);
    let _ = tauri::Emitter::emit(&ctx.app, "show-run", &id);
    Json(json!({ "ok": true })).into_response()
}

async fn start_run(State(ctx): State<Arc<Ctx>>, Json(req): Json<StartRun>) -> Response {
    match ctx.engine.start_run(req) {
        Ok(run) => (StatusCode::CREATED, Json(run)).into_response(),
        Err(e) => from_app(e),
    }
}

/// A webhook's call: what to ask, and the ticket when there is one. The folder is the trigger's, never the caller's.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HookCall {
    request: Option<String>,
    ticket: Option<crate::engine::TicketRef>,
}

async fn start_from_webhook(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, body: Option<Json<HookCall>>) -> Response {
    let call = body.map(|Json(c)| c).unwrap_or_default();
    match ctx.engine.start_from_webhook(&id, call.request.as_deref(), call.ticket.as_ref()) {
        Ok(run) => (StatusCode::CREATED, Json(run)).into_response(),
        Err(e) => from_app(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Decision {
    decision: String,
    reason: Option<String>,
    /// Who decided, as Tracket knows them
    by: Option<String>,
    /// `once` (the default) or `always`: remember an approved tool ask as a rule for that agent
    scope: Option<String>,
    /// Hold the decision this many seconds (1 to 30) so it can be undone with `POST /v1/approvals/{id}/undo`
    undo_seconds: Option<u32>,
}

async fn decide(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Json(d): Json<Decision>) -> Response {
    let approve = match d.decision.as_str() {
        "approve" => true,
        "reject" => false,
        _ => return error(StatusCode::BAD_REQUEST, "`decision` must be approve or reject"),
    };
    let always = match d.scope.as_deref() {
        None | Some("once") => false,
        Some("always") => true,
        Some(_) => return error(StatusCode::BAD_REQUEST, "`scope` must be once or always"),
    };
    let by = d.by.unwrap_or_else(|| "Tracket".into());
    if let Some(seconds) = d.undo_seconds.filter(|s| *s > 0) {
        return respond(ctx.engine.hold_decision(&id, approve, d.reason, &by, always, seconds).map(|held| json!({ "ok": true, "held": held })));
    }
    respond(ctx.engine.decide_with(&id, approve, d.reason, &by, always).map(|rule| json!({ "ok": true, "rule": rule })))
}

/// Takes back a decision still held (see `undoSeconds`); 409 once it was applied.
async fn undo_decision(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Query(q): Query<By>) -> Response {
    let by = q.by.unwrap_or_else(|| "Tracket".into());
    respond(ctx.engine.undo_decision(&id, &by).map(|()| json!({ "ok": true })))
}

/// Every pending approval of every run, oldest first: one list for a Requests screen or a badge.
async fn pending_approvals(State(ctx): State<Arc<Ctx>>) -> Response {
    respond(ctx.engine.pending_approvals().map(|approvals| json!({ "approvals": approvals })))
}

/// Server-sent events: a `snapshot` first, then what changed (see `events.rs`). It is behind the same bearer token,
/// so a browser's EventSource (no headers) can't use it; the apps read it from their own side.
async fn events(State(ctx): State<Arc<Ctx>>) -> Response {
    use axum::response::sse::{Event, KeepAlive, Sse};
    use tokio::sync::broadcast::error::RecvError;

    // Listen before looking, so a change between the two is not lost
    let wake = ctx.events.subscribe();
    let first = match ctx.engine.picture() {
        Ok(p) => p,
        Err(e) => return from_app(e),
    };
    let (name, data) = first.snapshot();
    let hello = Event::default().event(name).data(data.to_string());

    // Agents' messages come by the dozen: `job.said` goes out at most once a second (and the last one, after the
    // second), while everything else goes at once. `hold` is when the next `job.said` may go.
    let stream = futures_util::stream::unfold((ctx, wake, first, vec![hello], None::<tokio::time::Instant>), |(ctx, mut wake, mut seen, mut queue, mut hold)| async move {
        loop {
            if !queue.is_empty() {
                let event = queue.remove(0);
                return Some((Ok::<_, std::convert::Infallible>(event), (ctx, wake, seen, queue, hold)));
            }
            let woke = match hold {
                Some(until) => tokio::time::timeout_at(until, wake.recv()).await.ok(),
                None => Some(wake.recv().await),
            };
            if let Some(Err(RecvError::Closed)) = woke {
                return None;
            }
            let Ok(mut now) = ctx.engine.picture() else { continue };
            let mut events = crate::events::diff(&seen, &now, |id| ctx.engine.approval_state(id));
            let said = events.iter().any(|(name, _)| *name == "job.said");
            let may = hold.map_or(true, |until| tokio::time::Instant::now() >= until);
            if said && !may {
                // Not yet: what was said stays owed, because `seen` keeps the old counts
                events.retain(|(name, _)| *name != "job.said");
                now.said = seen.said.clone();
            } else {
                hold = if said {
                    Some(tokio::time::Instant::now() + std::time::Duration::from_secs(1))
                } else if may {
                    None
                } else {
                    hold
                };
            }
            seen = now;
            for (name, data) in events {
                queue.push(Event::default().event(name).data(data.to_string()));
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default()).into_response()
}

async fn approval_rules(State(ctx): State<Arc<Ctx>>) -> Response {
    respond(ctx.engine.approval_rules().map(|rules| json!({ "rules": rules })))
}

async fn remove_approval_rule(State(ctx): State<Arc<Ctx>>, Path(id): Path<i64>) -> Response {
    respond(ctx.engine.remove_approval_rule(id).map(|()| json!({ "ok": true })))
}

#[derive(Deserialize)]
struct NewNote {
    body: String,
    /// A step or an agent type it is for; everyone when left out
    to: Option<String>,
    /// Who wrote it, as Tracket knows them
    by: Option<String>,
}

/// A run's findings, also in the run itself: for a caller that only wants them.
async fn run_findings(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>) -> Response {
    respond(ctx.engine.findings(&id).map(|findings| json!({ "findings": findings })))
}

async fn post_note(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Json(n): Json<NewNote>) -> Response {
    let by = n.by.unwrap_or_else(|| "Tracket".into());
    match ctx.engine.post_note(&id, &by, &n.body, n.to.as_deref()) {
        Ok(note) => (StatusCode::CREATED, Json(note)).into_response(),
        Err(e) => from_app(e),
    }
}

#[derive(Deserialize)]
struct By {
    by: Option<String>,
}

/// No body needed: who cancelled comes as `?by=`.
async fn cancel(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Query(q): Query<By>) -> Response {
    let by = q.by.unwrap_or_else(|| "Tracket".into());
    respond(ctx.engine.cancel_run(&id, &by).map(|()| json!({ "ok": true })))
}

/// Stops one agent of a run; who stopped it comes as `?by=`.
async fn stop_job(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Query(q): Query<By>) -> Response {
    let by = q.by.unwrap_or_else(|| "Tracket".into());
    respond(ctx.engine.stop_job(&id, &by).map(|()| json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Say {
    text: String,
    /// Who wrote it, as the app knows them
    by: Option<String>,
}

/// A message to the agent of a step (see ADR 0004). 409 when the agent host is down or the step never started.
async fn say(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Json(s): Json<Say>) -> Response {
    let by = s.by.unwrap_or_else(|| "Tracket".into());
    respond(ctx.engine.say_from_app(&id, &s.text, &by).map(|()| json!({ "ok": true })))
}

#[derive(Deserialize)]
struct After {
    after: Option<i64>,
}

/// The conversation with a step's agent; `?after=<seq>` for what came since the last line the app has.
async fn transcript(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>, Query(q): Query<After>) -> Response {
    respond(ctx.engine.transcript(&id, q.after.unwrap_or(0)))
}

async fn retry(State(ctx): State<Arc<Ctx>>, Path(id): Path<String>) -> Response {
    respond(ctx.engine.retry_job(&id).map(|()| json!({ "ok": true })))
}

pub fn router(ctx: Arc<Ctx>) -> Router {
    Router::new()
        .route("/v1/health", get(health))
        .route("/v1/workflows", get(workflows))
        .route("/v1/runs", get(list_runs).post(start_run))
        .route("/v1/questions", post(ask_question))
        .route("/v1/questions/{id}", get(question))
        .route("/v1/questions/{id}/follow-ups", post(follow_up))
        .route("/v1/questions/{id}/cancel", post(cancel_question))
        .route("/v1/workflows/{id}/start", post(start_from_webhook))
        .route("/v1/tickets", get(tickets))
        .route("/v1/runs/{id}/show", post(show_run))
        .route("/v1/runs/{id}/cancel", post(cancel))
        .route("/v1/runs/{id}/notes", post(post_note))
        .route("/v1/runs/{id}/findings", get(run_findings))
        .route("/v1/jobs/{id}/retry", post(retry))
        .route("/v1/jobs/{id}/stop", post(stop_job))
        .route("/v1/jobs/{id}/say", post(say))
        .route("/v1/jobs/{id}/transcript", get(transcript))
        .route("/v1/approvals", get(pending_approvals))
        .route("/v1/events", get(events))
        .route("/v1/approvals/{id}", post(decide))
        .route("/v1/approvals/{id}/undo", post(undo_decision))
        .route("/v1/approval-rules", get(approval_rules))
        .route("/v1/approval-rules/{id}", axum::routing::delete(remove_approval_rule))
        .layer(middleware::from_fn_with_state(ctx.clone(), require_token))
        .with_state(ctx)
}

/// Binds and serves. A port already taken is reported in the UI rather than ending the app.
pub fn serve(ctx: Arc<Ctx>) {
    tauri::async_runtime::spawn(async move {
        let addr = address();
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(listener) => {
                ctx.set_api(Ok(addr));
                if let Err(e) = axum::serve(listener, router(ctx.clone())).await {
                    ctx.set_api(Err(format!("The local API stopped: {e}")));
                }
            }
            Err(e) => ctx.set_api(Err(format!("Couldn't listen on {addr}: {e}"))),
        }
    });
}
