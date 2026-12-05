// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! HTTP face of the delivery server: POST JSON to /v0/<job>.
//! No cookies, no logs of bodies, no IP stored by this code.
use std::sync::Arc;

use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
use burumy_mls_proto::*;

use crate::{Ds, DsError};

impl IntoResponse for DsError {
    fn into_response(self) -> axum::response::Response {
        let code = match self {
            DsError::Bad(_) => StatusCode::BAD_REQUEST,
            DsError::Forbidden => StatusCode::FORBIDDEN,
            DsError::NotFound => StatusCode::NOT_FOUND,
            DsError::Conflict(_) => StatusCode::CONFLICT,
            DsError::Full => StatusCode::INSUFFICIENT_STORAGE,
            DsError::TooMany => StatusCode::TOO_MANY_REQUESTS,
            DsError::Locked => StatusCode::LOCKED,
        };
        let epoch = if let DsError::Conflict(e) = self { Some(e) } else { None };
        (code, Json(serde_json::json!({ "error": code.as_u16(), "epoch": epoch }))).into_response()
    }
}

type S = State<Arc<Ds>>;
type R<T> = Result<Json<T>, DsError>;
fn ok() -> Json<serde_json::Value> {
    Json(serde_json::json!({}))
}

async fn create_queue(State(d): S, Json(r): Json<CreateQueue>) -> R<CreateQueueOk> {
    d.create_queue(r).map(Json)
}
async fn send(State(d): S, Json(r): Json<Send>) -> R<serde_json::Value> {
    d.send(r).map(|_| ok())
}
async fn fetch(State(d): S, Json(r): Json<Fetch>) -> R<FetchOk> {
    d.fetch(r).map(Json)
}
async fn ack(State(d): S, Json(r): Json<Ack>) -> R<serde_json::Value> {
    d.ack(r).map(|_| ok())
}
async fn publish(State(d): S, headers: axum::http::HeaderMap, Json(r): Json<Publish>) -> R<serde_json::Value> {
    // The TLS proxy in front (Caddy) says who connected; counts sign-ups.
    // The LAST address is the one our own proxy added: earlier ones can be
    // typed in by the caller (실전 시험 2026-12-02: a forged first entry
    // gave a fresh "address" for every sign-up behind an appending proxy).
    d.publish_from(r, last_forwarded(&headers)).map(|_| ok())
}
/// The address our own proxy added (last X-Forwarded-For entry).
fn last_forwarded(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit(',').next()).map(str::trim)
}
async fn claim(State(d): S, Json(r): Json<Claim>) -> R<ClaimOk> {
    d.claim(r).map(Json)
}
async fn unpublish(State(d): S, Json(r): Json<Unpublish>) -> R<serde_json::Value> {
    d.unpublish(r).map(|_| ok())
}
async fn backup_put(State(d): S, Json(r): Json<BackupPut>) -> R<serde_json::Value> {
    d.backup_put(r).map(|_| ok())
}
async fn backup_get(State(d): S, Json(r): Json<BackupGet>) -> R<BackupGetOk> {
    d.backup_get(r).map(Json)
}
async fn login_put(State(d): S, Json(r): Json<LoginPut>) -> R<serde_json::Value> {
    d.login_put(r).map(|_| ok())
}
async fn login_get(State(d): S, Json(r): Json<LoginGet>) -> R<LoginGetOk> {
    d.login_get(r).map(Json)
}
async fn login_oprf(State(d): S, Json(r): Json<LoginOprf>) -> R<LoginOprfOk> {
    d.login_oprf(r).map(Json)
}
async fn call_key(State(d): S, Json(_r): Json<CallKey>) -> R<CallKeyOk> {
    d.call_key().map(Json)
}
async fn call_tickets(State(d): S, Json(r): Json<CallTickets>) -> R<CallTicketsOk> {
    d.call_tickets(r).map(Json)
}
async fn feed_passes(State(d): S, Json(r): Json<FeedPasses>) -> R<FeedPassesOk> {
    d.feed_passes(r).map(Json)
}
async fn addr_list(State(d): S, Json(r): Json<AddrList>) -> R<AddrListOk> {
    d.addr_list(r).map(Json)
}
async fn invite_passes(State(d): S, Json(r): Json<InvitePasses>) -> R<FeedPassesOk> {
    d.invite_passes(r).map(Json)
}
async fn call_redeem(State(d): S, Json(r): Json<CallRedeem>) -> R<serde_json::Value> {
    d.call_redeem(r).map(|_| ok())
}
async fn account_delete(State(d): S, Json(r): Json<AccountDelete>) -> R<serde_json::Value> {
    d.account_delete(r).map(|_| ok())
}
async fn account_close(State(d): S, Json(r): Json<AccountClose>) -> R<serde_json::Value> {
    d.account_close(r).map(|_| ok())
}
async fn queue_delete(State(d): S, Json(r): Json<QueueDelete>) -> R<serde_json::Value> {
    d.queue_delete(r).map(|_| ok())
}
async fn backup_delete(State(d): S, Json(r): Json<BackupDelete>) -> R<serde_json::Value> {
    d.backup_delete(r).map(|_| ok())
}
async fn seq_init(State(d): S, Json(r): Json<SeqInit>) -> R<SeqOk> {
    d.seq_init(r).map(Json)
}
async fn seq_commit(State(d): S, Json(r): Json<SeqCommit>) -> R<SeqOk> {
    d.seq_commit(r).map(Json)
}

async fn set_wake(State(d): S, Json(r): Json<QueueWake>) -> R<serde_json::Value> {
    d.set_wake(r).map(|_| ok())
}
async fn profile_put(State(d): S, Json(r): Json<ProfilePut>) -> R<serde_json::Value> {
    d.profile_put(r).map(|_| ok())
}
async fn profile_get(State(d): S, Json(r): Json<ProfileGet>) -> R<ProfileGetOk> {
    d.profile_get(r).map(Json)
}
async fn feed_create(State(d): S, Json(r): Json<FeedCreate>) -> R<serde_json::Value> {
    d.feed_create(r).map(|_| ok())
}
async fn feed_post(State(d): S, Json(r): Json<FeedPost>) -> R<serde_json::Value> {
    d.feed_post(r).map(|seq| Json(serde_json::json!({ "seq": seq })))
}
async fn feed_read(State(d): S, Json(r): Json<FeedRead>) -> R<FetchOk> {
    d.feed_read(r).map(Json)
}
async fn feed_view(State(d): S, headers: axum::http::HeaderMap, Json(r): Json<FeedView>) -> R<serde_json::Value> {
    d.feed_view_from(r, last_forwarded(&headers)).map(|_| ok())
}
async fn feed_react(State(d): S, Json(r): Json<FeedReact>) -> R<serde_json::Value> {
    d.feed_react(r).map(|_| ok())
}
async fn uik_get(State(d): S, Json(r): Json<UikGet>) -> R<UikGetOk> {
    d.uik_get(r).map(Json)
}
async fn addr_put(State(d): S, Json(r): Json<AddrPut>) -> R<serde_json::Value> {
    d.addr_put(r).map(|_| ok())
}
async fn addr_get(State(d): S, Json(r): Json<AddrGet>) -> R<AddrGetOk> {
    d.addr_get(r).map(Json)
}
async fn addr_web_put(State(d): S, Json(r): Json<AddrWebPut>) -> R<serde_json::Value> {
    d.addr_web_put(r).map(|_| ok())
}
async fn addr_web_get(State(d): S, Json(r): Json<AddrWebGet>) -> R<AddrWebGetOk> {
    d.addr_web_get(r).map(Json)
}
async fn addr_web_photo(State(d): S, Json(r): Json<AddrWebPhoto>) -> R<AddrWebPhotoOk> {
    d.addr_web_photo(r).map(Json)
}
async fn addr_web_search(State(d): S, Json(r): Json<AddrWebSearch>) -> R<AddrWebSearchOk> {
    d.addr_web_search(r).map(Json)
}
async fn addr_web_list(State(d): S, Json(r): Json<AddrWebList>) -> R<AddrWebListOk> {
    d.addr_web_list(r).map(Json)
}
async fn addr_del(State(d): S, Json(r): Json<AddrDel>) -> R<serde_json::Value> {
    d.addr_del(r).map(|_| ok())
}
async fn dir_hide(State(d): S, Json(r): Json<DirHide>) -> R<serde_json::Value> {
    d.dir_hide(r).map(|_| ok())
}
async fn name_check(State(d): S, Json(r): Json<NameCheck>) -> R<NameCheckOk> {
    d.name_check(r).map(Json)
}
async fn addr_search(State(d): S, Json(r): Json<AddrSearch>) -> R<AddrSearchOk> {
    d.addr_search(r).map(Json)
}
async fn id_token(State(d): S, Json(r): Json<IdToken>) -> R<IdTokenOk> {
    d.id_token(r).map(Json)
}
/// For our small services (Matrix OpenID shape): ?access_token=… ->
/// {"sub": "@user:<server name>"}.
async fn userinfo(State(d): S, uri: axum::http::Uri) -> axum::response::Response {
    let token = uri.query().unwrap_or_default().split('&').find_map(|kv| kv.strip_prefix("access_token=")).unwrap_or_default();
    match d.id_user(token) {
        Some(u) => Json(serde_json::json!({ "sub": format!("@{u}:{}", d.name()) })).into_response(),
        None => DsError::Forbidden.into_response(),
    }
}
async fn standing(State(d): S, Json(r): Json<Standing>) -> R<StandingOk> {
    d.standing(r).map(Json)
}
/// The notice every app shows (maintenance etc.); public, same for all.
async fn notice(State(d): S) -> Json<crate::opstats::Notice> {
    Json(d.notice_now())
}
async fn notice_post(State(d): S, Json(_): Json<NoticeGet>) -> R<NoticeOk> {
    Ok(Json(d.notice_now()))
}
async fn report_put(State(d): S, Json(r): Json<ReportPut>) -> R<serde_json::Value> {
    d.report_put(r).map(|_| ok())
}
async fn feed_comment(State(d): S, Json(r): Json<FeedComment>) -> R<FeedCommentOk> {
    d.feed_comment(r).map(Json)
}
async fn feed_uncomment(State(d): S, Json(r): Json<FeedUncomment>) -> R<serde_json::Value> {
    d.feed_uncomment(r).map(|_| ok())
}
async fn feed_comments(State(d): S, Json(r): Json<FeedComments>) -> R<FetchOk> {
    d.feed_comments(r).map(Json)
}
async fn feed_stats(State(d): S, Json(r): Json<FeedStats>) -> R<FeedStatsOk> {
    d.feed_stats(r).map(Json)
}
async fn blob_create(State(d): S, Json(r): Json<BlobCreate>) -> R<serde_json::Value> {
    d.blob_create(r).map(|_| ok())
}
async fn blob_put(State(d): S, Json(r): Json<BlobPut>) -> R<serde_json::Value> {
    d.blob_put(r).map(|_| ok())
}
async fn blob_have(State(d): S, Json(r): Json<BlobHave>) -> R<BlobHaveOk> {
    d.blob_have(r).map(Json)
}
async fn blob_get(State(d): S, Json(r): Json<BlobGet>) -> R<BlobGetOk> {
    d.blob_get(r).map(Json)
}

/// Serve on an open listener (tests and embedders; main.rs does the same).
pub async fn serve(l: tokio::net::TcpListener, ds: Arc<Ds>) -> std::io::Result<()> {
    axum::serve(l, router(ds)).await
}

/// Browsers (the web app) may call from another site. Safe for any site:
/// no cookies or logins here, every request carries its own proof.
async fn cors(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    use axum::http::{HeaderValue, Method, header};
    let pre = req.method() == Method::OPTIONS;
    let mut r = if pre { StatusCode::NO_CONTENT.into_response() } else { next.run(req).await };
    let h = r.headers_mut();
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    if pre {
        h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("POST"));
        h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("content-type"));
        h.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("86400"));
    }
    r
}

pub fn router(ds: Arc<Ds>) -> Router {
    routes(ds).layer(axum::middleware::from_fn(cors))
}

/// The routes plus the Oblivious HTTP door (step 11): POST /v0/ohttp opens a
/// sealed call from a relay and answers it with the same routes.
pub fn router_with_gateway(ds: Arc<Ds>, gw: Option<Arc<ohttp::Server>>) -> Router {
    let Some(gw) = gw else { return router(ds) };
    let inner = routes(ds.clone());
    let keys = crate::ohttp_gw::public_list(&gw);
    routes(ds)
        .route(
            "/v0/ohttp",
            post(move |body: axum::body::Bytes| crate::ohttp_gw::handle(gw.clone(), inner.clone(), body)),
        )
        .route(
            "/v0/ohttp/keys",
            axum::routing::get(move || async move { ([(axum::http::header::CONTENT_TYPE, "application/ohttp-keys")], keys.clone()) }),
        )
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BLOB * 2 + 4096))
        .layer(axum::middleware::from_fn(cors))
}

/// Serve with the gateway (tests and main.rs).
pub async fn serve_with_gateway(l: tokio::net::TcpListener, ds: Arc<Ds>, gw: Option<Arc<ohttp::Server>>) -> std::io::Result<()> {
    axum::serve(l, router_with_gateway(ds, gw)).await
}

fn routes(ds: Arc<Ds>) -> Router {
    Router::new()
        .route("/v0/queue/create", post(create_queue))
        .route("/v0/send", post(send))
        .route("/v0/queue/fetch", post(fetch))
        .route("/v0/queue/ack", post(ack))
        .route("/v0/dir/publish", post(publish))
        .route("/v0/dir/claim", post(claim))
        .route("/v0/dir/unpublish", post(unpublish))
        .route("/v0/dir/hide", post(dir_hide))
        .route("/v0/dir/invites", post(invite_passes))
        .route("/v0/addr/list", post(addr_list))
        .route("/v0/backup/put", post(backup_put))
        .route("/v0/backup/get", post(backup_get))
        .route("/v0/backup/delete", post(backup_delete))
        .route("/v0/login/put", post(login_put))
        .route("/v0/login/get", post(login_get))
        .route("/v0/login/oprf", post(login_oprf))
        .route("/v0/account/delete", post(account_delete))
        .route("/v0/account/close", post(account_close))
        .route("/v0/call/key", post(call_key))
        .route("/v0/call/tickets", post(call_tickets))
        .route("/v0/call/redeem", post(call_redeem))
        .route("/v0/feed/passes", post(feed_passes))
        .route("/v0/queue/delete", post(queue_delete))
        .route("/v0/seq/init", post(seq_init))
        .route("/v0/seq/commit", post(seq_commit))
        .route("/v0/queue/wake", post(set_wake))
        .route("/v0/profile/put", post(profile_put))
        .route("/v0/profile/get", post(profile_get))
        .route("/v0/feed/create", post(feed_create))
        .route("/v0/feed/post", post(feed_post))
        .route("/v0/feed/read", post(feed_read))
        .route("/v0/feed/view", post(feed_view))
        .route("/v0/feed/react", post(feed_react))
        .route("/v0/feed/stats", post(feed_stats))
        .route("/v0/dir/uik", post(uik_get))
        .route("/v0/report", post(report_put))
        .route("/v0/id/token", post(id_token))
        .route("/v0/account/standing", post(standing))
        .route("/v0/notice", axum::routing::get(notice).post(notice_post))
        .route("/v0/addr/put", post(addr_put))
        .route("/v0/addr/get", post(addr_get))
        .route("/v0/addr/del", post(addr_del))
        .route("/v0/addr/search", post(addr_search))
        .route("/v0/addr/web/put", post(addr_web_put))
        .route("/v0/addr/web/get", post(addr_web_get))
        .route("/v0/addr/web/photo", post(addr_web_photo))
        .route("/v0/addr/web/list", post(addr_web_list))
        .route("/v0/addr/web/search", post(addr_web_search))
        .route("/v0/name/check", post(name_check))
        .route("/_matrix/federation/v1/openid/userinfo", axum::routing::get(userinfo))
        .route("/v0/feed/comment", post(feed_comment))
        .route("/v0/feed/uncomment", post(feed_uncomment))
        .route("/v0/feed/comments", post(feed_comments))
        .route("/v0/blob/create", post(blob_create))
        .route("/v0/blob/put", post(blob_put))
        .route("/v0/blob/get", post(blob_get))
        .route("/v0/blob/have", post(blob_have))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BLOB * 2))
        .with_state(ds)
}
