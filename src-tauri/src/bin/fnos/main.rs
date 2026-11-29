mod commands;
mod files;

use axum::{
    extract::{DefaultBodyLimit, Multipart, Path as Route, Request, State},
    http::{header, HeaderMap, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use excel_workbench::{engine::Engine, model::*, rename::RenameService, split::SplitService};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tower_http::services::{ServeDir, ServeFile};

const BASE: &str = "/app/gridflow";
const MAX_UPLOAD: usize = 500 * 1024 * 1024;
const MAX_COMMAND: usize = 32 * 1024 * 1024;

type HttpResult<T> = std::result::Result<T, HttpError>;

struct HttpError(StatusCode, AppError);

impl From<AppError> for HttpError {
    fn from(error: AppError) -> Self {
        let status = match error.code.as_str() {
            "PATH" | "ACCESS" | "LOCKED" => StatusCode::FORBIDDEN,
            "NOT_FOUND" => StatusCode::NOT_FOUND,
            "LIMIT" => StatusCode::PAYLOAD_TOO_LARGE,
            "BUSY" | "STALE" => StatusCode::CONFLICT,
            "INTERNAL" => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::BAD_REQUEST,
        };
        Self(status, error)
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

struct Workbench {
    core: Arc<Engine>,
    rename: RenameService,
    split: SplitService,
    uploads: PathBuf,
    exports: PathBuf,
    splits: PathBuf,
}

impl Workbench {
    fn open(root: &Path) -> Result<Self> {
        let core = Engine::open(root)?;
        let split = SplitService::new(&core)?;
        let uploads = root.join("web-uploads");
        let exports = root.join("web-exports");
        let splits = root.join("web-splits");
        for path in [&uploads, &exports, &splits] {
            std::fs::create_dir_all(path)?;
        }
        Ok(Self {
            core,
            rename: RenameService::default(),
            split,
            uploads,
            exports,
            splits,
        })
    }
}

struct Server {
    root: PathBuf,
    users: Mutex<HashMap<u32, Arc<Workbench>>>,
}

impl Server {
    fn workspace(&self, uid: u32) -> Result<Arc<Workbench>> {
        let mut users = self.users.lock().unwrap();
        if let Some(workspace) = users.get(&uid) {
            return Ok(workspace.clone());
        }
        let workspace = Arc::new(Workbench::open(&self.root.join(uid.to_string()))?);
        users.insert(uid, workspace.clone());
        Ok(workspace)
    }
}

async fn blocking<T: Send + 'static>(
    action: impl FnOnce() -> Result<T> + Send + 'static,
) -> HttpResult<T> {
    Ok(tokio::task::spawn_blocking(action)
        .await
        .map_err(|_| AppError::new("INTERNAL", "后台操作意外中断，请重试"))??)
}

async fn require_gateway(mut request: Request, next: Next) -> Response {
    let headers = request.headers();
    let identity = headers
        .get("x-trim-userid")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u32>().ok());
    let Some(uid) = identity.filter(|_| headers.get_all("x-trim-userid").iter().count() == 1)
    else {
        return (StatusCode::UNAUTHORIZED, "请登录飞牛桌面后重新打开汇格。").into_response();
    };
    if request.method() == Method::POST && headers.get("x-gridflow-action").is_none_or(|v| v != "1")
    {
        return HttpError::from(AppError::new("ACCESS", "此操作需从汇格页面发起")).into_response();
    }
    let workspace_id = uid.to_string();
    if headers
        .get("x-gridflow-workspace")
        .is_some_and(|v| v != workspace_id.as_str())
    {
        return (
            StatusCode::CONFLICT,
            Json(AppError::new(
                "WORKSPACE_CHANGED",
                "飞牛账号已切换，正在重新打开工作台",
            )),
        )
            .into_response();
    }
    request.extensions_mut().insert(uid);
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert("x-gridflow-workspace", workspace_id.parse().unwrap());
    headers.insert(header::CACHE_CONTROL, "private, no-store".parse().unwrap());
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'self'".parse().unwrap());
    response
}

async fn command(
    State(server): State<Arc<Server>>,
    axum::Extension(uid): axum::Extension<u32>,
    Route(name): Route<String>,
    Json(args): Json<Value>,
) -> HttpResult<Json<commands::Reply>> {
    blocking(move || {
        let workspace = server.workspace(uid)?;
        commands::dispatch(&workspace, &name, args)
    })
    .await
    .map(Json)
}

async fn upload(
    State(server): State<Arc<Server>>,
    axum::Extension(uid): axum::Extension<u32>,
    Route(kind): Route<String>,
    multipart: Multipart,
) -> HttpResult<Json<Vec<String>>> {
    let folder = match kind.as_str() {
        "files" => false,
        "folder" => true,
        _ => return Err(AppError::new("PATH", "未知的上传方式").into()),
    };
    let workspace = blocking(move || server.workspace(uid)).await?;
    workspace.core.guard()?;
    files::upload(&workspace.uploads, folder, multipart)
        .await
        .map(Json)
}

async fn download(
    State(server): State<Arc<Server>>,
    axum::Extension(uid): axum::Extension<u32>,
    Route((token, name)): Route<(String, String)>,
) -> HttpResult<impl IntoResponse> {
    let encoded_name =
        percent_encoding::utf8_percent_encode(&name, percent_encoding::NON_ALPHANUMERIC)
            .to_string();
    let path = blocking(move || {
        let workspace = server.workspace(uid)?;
        workspace.core.guard()?;
        files::download_path(&workspace.exports, &token, &name)
    })
    .await?;
    let file = tokio::fs::File::open(&path).await.map_err(AppError::from)?;
    let size = file.metadata().await.map_err(AppError::from)?.len();
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_LENGTH, size.into());
    headers.insert(
        header::CONTENT_TYPE,
        "application/octet-stream".parse().unwrap(),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        format!("attachment; filename*=UTF-8''{encoded_name}")
            .parse()
            .unwrap(),
    );
    Ok((
        headers,
        axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    ))
}

fn router(root: PathBuf, web: PathBuf) -> Router {
    let server = Arc::new(Server {
        root,
        users: Mutex::new(HashMap::new()),
    });
    let api = Router::new()
        .route(
            "/command/{name}",
            post(command).layer(DefaultBodyLimit::max(MAX_COMMAND)),
        )
        .route(
            "/upload/{kind}",
            post(upload).layer(DefaultBodyLimit::max(MAX_UPLOAD + 8 * 1024 * 1024)),
        )
        .route("/download/{token}/{name}", get(download))
        .with_state(server);
    let index = ServeFile::new(web.join("index.html"));
    Router::new()
        .route_service(BASE, index.clone())
        .route_service(&format!("{BASE}/"), index)
        .nest(&format!("{BASE}/api"), api)
        .nest_service(&format!("{BASE}/assets"), ServeDir::new(web.join("assets")))
        .layer(middleware::from_fn(require_gateway))
}

#[cfg(unix)]
#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::signal::unix::{signal, SignalKind};

    let target = PathBuf::from(std::env::var_os("TRIM_APPDEST").ok_or("缺少 TRIM_APPDEST")?);
    let root = PathBuf::from(std::env::var_os("TRIM_PKGVAR").ok_or("缺少 TRIM_PKGVAR")?)
        .join("workspaces");
    std::fs::create_dir_all(&root)?;
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))?;
    let root = root.canonicalize()?;
    let socket = target.join("app.sock");
    let mut stop = signal(SignalKind::terminate())?;
    let listener = tokio::net::UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o660))?;
    let result = axum::serve(listener, router(root, target.join("web")))
        .with_graceful_shutdown(async move {
            stop.recv().await;
        })
        .await;
    std::fs::remove_file(&socket)?;
    Ok(result?)
}

#[cfg(not(unix))]
fn main() {
    eprintln!("gridflow-fnos 需要飞牛 fnOS 的 Unix Socket 网关。");
    std::process::exit(1);
}
