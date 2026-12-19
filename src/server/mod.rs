pub mod export;
pub mod snapshot;

use std::borrow::Cow;
use std::net::SocketAddr;
use std::process::Command;
use std::sync::{Arc, Mutex as StdMutex, RwLock};

use axum::body::Bytes;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::db::sync::SyncRepoCache;
use crate::db::{self, DbError, DbLoadOptions};
use crate::graph::PkgId;
use crate::graph::whatif::{simulate_with_options, trace_explicit_paths};

use self::snapshot::{GraphSnapshot, GraphSummary};

#[derive(RustEmbed)]
#[folder = "web/dist"]
pub(crate) struct WebAssets;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("{0}")]
    Db(#[from] DbError),

    #[error("failed to bind address '{addr}': {source}")]
    Bind {
        addr: String,
        #[source]
        source: std::io::Error,
    },

    #[error("HTTP server error: {0}")]
    Serve(#[source] std::io::Error),
}

#[derive(Clone)]
pub struct AppState {
    options: DbLoadOptions,
    snapshot: Arc<RwLock<Arc<GraphSnapshot>>>,
    rebuild_gate: Arc<Mutex<()>>,
    sync_cache: Arc<StdMutex<SyncRepoCache>>,
}

impl AppState {
    pub fn initialize(options: DbLoadOptions) -> Result<Self, DbError> {
        let mut sync_cache = SyncRepoCache::default();
        let initial = Arc::new(GraphSnapshot::build_with_sync_cache(
            &options,
            Some(&mut sync_cache),
        )?);
        Ok(Self {
            options,
            snapshot: Arc::new(RwLock::new(initial)),
            rebuild_gate: Arc::new(Mutex::new(())),
            sync_cache: Arc::new(StdMutex::new(sync_cache)),
        })
    }

    pub fn current_cached(&self) -> Arc<GraphSnapshot> {
        match self.snapshot.read() {
            Ok(guard) => Arc::clone(&guard),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    pub async fn get_or_refresh(&self, force: bool) -> Result<(Arc<GraphSnapshot>, bool), DbError> {
        let cached = self.current_cached();
        let current_mtime = db::local_dir_mtime(&self.options.db_path)?;

        if !force && current_mtime == cached.local_mtime {
            return Ok((cached, false));
        }

        // Serialize rebuilds while never holding the snapshot write lock during I/O or layout.
        let _gate = self.rebuild_gate.lock().await;

        let latest = self.current_cached();
        let recheck_mtime = db::local_dir_mtime(&self.options.db_path)?;
        if !force && recheck_mtime == latest.local_mtime {
            return Ok((latest, false));
        }

        let opts = self.options.clone();
        let sync_cache = Arc::clone(&self.sync_cache);
        let rebuilt = tokio::task::spawn_blocking(move || {
            let mut guard = match sync_cache.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            GraphSnapshot::build_with_sync_cache(&opts, Some(&mut guard))
        })
        .await
        .map_err(|err| DbError::LocalDirRead {
            path: self.options.db_path.clone(),
            source: std::io::Error::other(format!("snapshot rebuild task failed: {err}")),
        })??;
        let rebuilt_arc = Arc::new(rebuilt);

        match self.snapshot.write() {
            Ok(mut guard) => *guard = Arc::clone(&rebuilt_arc),
            Err(poisoned) => *poisoned.into_inner() = Arc::clone(&rebuilt_arc),
        }

        Ok((rebuilt_arc, true))
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/graph", get(handle_get_graph))
        .route("/api/whatif", post(handle_post_whatif))
        .route("/api/trace/{pkg}", get(handle_get_trace))
        .route("/api/reload", post(handle_post_reload))
        .fallback(handle_static)
        .with_state(state)
}

pub async fn bind_listener(
    host: &str,
    port: u16,
) -> Result<(TcpListener, SocketAddr), ServerError> {
    let addr_str = format!("{host}:{port}");
    let listener = TcpListener::bind(&addr_str)
        .await
        .map_err(|source| ServerError::Bind {
            addr: addr_str,
            source,
        })?;
    let local_addr = listener.local_addr().map_err(ServerError::Serve)?;
    Ok((listener, local_addr))
}

pub fn run_server(
    options: DbLoadOptions,
    host: &str,
    port: u16,
    open_browser: bool,
) -> Result<(), ServerError> {
    let state = AppState::initialize(options)?;
    let initial = state.current_cached();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(ServerError::Serve)?;

    rt.block_on(async move {
        let (listener, local_addr) = bind_listener(host, port).await?;
        let url = format!("http://{local_addr}");
        eprintln!(
            "Ogive listening on {url} ({} packages indexed in {} ms)",
            initial.payload.summary.total_packages, initial.build_ms
        );

        if open_browser {
            let _ = Command::new("xdg-open").arg(&url).spawn();
        }

        let app = build_router(state);
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await
            .map_err(ServerError::Serve)
    })
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[derive(Serialize)]
struct ErrorEnvelope<'a> {
    error: ErrorBody<'a>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    kind: &'a str,
    message: String,
}

fn json_error(status: StatusCode, kind: &'static str, message: String) -> Response {
    let body = ErrorEnvelope {
        error: ErrorBody { kind, message },
    };
    let payload = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
    (
        status,
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        payload,
    )
        .into_response()
}

fn json_ok<T: Serialize>(value: &T) -> Response {
    match serde_json::to_vec(value) {
        Ok(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
            bytes,
        )
            .into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            err.to_string(),
        ),
    }
}

async fn handle_get_graph(State(state): State<AppState>) -> Response {
    match state.get_or_refresh(false).await {
        Ok((snapshot, _)) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            Bytes::from_owner(Arc::clone(&snapshot.pre_serialized_json)),
        )
            .into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "db_error",
            err.to_string(),
        ),
    }
}

#[derive(Deserialize)]
struct WhatIfRequest {
    snapshot_id: String,
    targets: Vec<PkgId>,
    #[serde(default)]
    cascade: bool,
    #[serde(default)]
    nosave: bool,
}

async fn checked_snapshot(
    state: &AppState,
    expected: Option<&str>,
) -> Result<Arc<GraphSnapshot>, Response> {
    let (snapshot, _) = state.get_or_refresh(false).await.map_err(|err| {
        json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "db_error",
            err.to_string(),
        )
    })?;
    if expected.is_some_and(|id| id != snapshot.payload.snapshot_id) {
        return Err(json_error(
            StatusCode::CONFLICT,
            "stale_snapshot",
            "Reload the graph before continuing".to_owned(),
        ));
    }
    Ok(snapshot)
}

async fn handle_post_whatif(
    State(state): State<AppState>,
    payload: Result<Json<WhatIfRequest>, JsonRejection>,
) -> Response {
    let Json(req) = match payload {
        Ok(json) => json,
        Err(rejection) => {
            return json_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                rejection.body_text(),
            );
        }
    };

    let snapshot = match checked_snapshot(&state, Some(&req.snapshot_id)).await {
        Ok(snapshot) => snapshot,
        Err(response) => return response,
    };
    let node_count = snapshot.graph.node_count();
    for &target in &req.targets {
        if target.index() >= node_count {
            return json_error(
                StatusCode::NOT_FOUND,
                "not_found",
                format!("package id '{}' is not installed", target.0),
            );
        }
    }

    let result = simulate_with_options(&snapshot.graph, &req.targets, req.cascade, req.nosave);
    json_ok(&result)
}

#[derive(Deserialize)]
struct TraceQuery {
    snapshot_id: Option<String>,
    #[serde(default)]
    include_opt: bool,
}

async fn handle_get_trace(
    State(state): State<AppState>,
    AxumPath(pkg): AxumPath<String>,
    Query(query): Query<TraceQuery>,
) -> Response {
    let snapshot = match checked_snapshot(&state, query.snapshot_id.as_deref()).await {
        Ok(snapshot) => snapshot,
        Err(response) => return response,
    };
    let target_id = snapshot.graph.lookup(&pkg).or_else(|| {
        pkg.parse::<u32>()
            .ok()
            .filter(|&raw| (raw as usize) < snapshot.graph.node_count())
            .map(PkgId)
    });

    let Some(id) = target_id else {
        return json_error(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("package '{pkg}' is not installed"),
        );
    };

    let result = trace_explicit_paths(&snapshot.graph, id, query.include_opt, None);
    json_ok(&result)
}

#[derive(Serialize)]
struct ReloadResponse {
    reloaded: bool,
    build_ms: u64,
    summary: GraphSummary,
}

async fn handle_post_reload(State(state): State<AppState>) -> Response {
    match state.get_or_refresh(true).await {
        Ok((snapshot, reloaded)) => json_ok(&ReloadResponse {
            reloaded,
            build_ms: snapshot.build_ms,
            summary: snapshot.payload.summary.clone(),
        }),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "db_error",
            err.to_string(),
        ),
    }
}

fn cow_to_bytes(data: Cow<'static, [u8]>) -> Bytes {
    match data {
        Cow::Borrowed(slice) => Bytes::from_static(slice),
        Cow::Owned(vec) => Bytes::from(vec),
    }
}

async fn handle_static(uri: Uri) -> Response {
    let raw_path = uri.path();
    if raw_path.starts_with("/api/") {
        return json_error(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("unknown endpoint '{raw_path}'"),
        );
    }

    let trimmed = raw_path.trim_start_matches('/');
    let lookup_path = if trimmed.is_empty() {
        "index.html"
    } else {
        trimmed
    };

    if let Some(asset) = WebAssets::get(lookup_path) {
        let mime = mime_guess::from_path(lookup_path)
            .first_or_octet_stream()
            .essence_str()
            .to_owned();
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
            cow_to_bytes(asset.data),
        )
            .into_response();
    }

    if let Some(index) = WebAssets::get("index.html") {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            cow_to_bytes(index.data),
        )
            .into_response();
    }

    (StatusCode::NOT_FOUND, "frontend assets not found").into_response()
}
