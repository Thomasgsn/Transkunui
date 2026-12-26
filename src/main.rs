#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod desktop;
mod model;
mod transcribe;

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::SystemTime,
};
use tch::Device;
use uuid::Uuid;

#[derive(Clone)]
struct App {
    desktop: bool,
    history: PathBuf,
    engine: Arc<Mutex<Option<(Device, model::Model)>>>,
    gpu: bool,
}

#[derive(Serialize, Deserialize)]
struct Item {
    id: Uuid,
    name: String,
    date: u64,
    device: String,
    duration: f64,
    notes: usize,
}

type ApiError = (StatusCode, Json<Value>);
fn error(status: StatusCode, message: &str) -> ApiError {
    (status, Json(json!({"error":message})))
}
fn internal(e: impl std::fmt::Display) -> ApiError {
    eprintln!("{e}");
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Operation failed. Check available disk space and try again.",
    )
}

async fn guard(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(':')
        .next();
    if !matches!(host, Some("127.0.0.1" | "localhost"))
        || (req.method() != "GET" && req.headers().get("x-transkun").is_none_or(|h| h != "local"))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

async fn state(State(app): State<App>) -> Result<Json<Value>, ApiError> {
    let mut files = tokio::fs::read_dir(&app.history).await.map_err(internal)?;
    let mut items = Vec::new();
    while let Some(file) = files.next_entry().await.map_err(internal)? {
        let path = file.path();
        if path.extension().is_some_and(|s| s == "json")
            && path.with_extension("mid").exists()
            && let Ok(raw) = tokio::fs::read(&path).await
            && let Ok(item) = serde_json::from_slice::<Item>(&raw)
        {
            items.push(item);
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.date));
    Ok(Json(
        json!({"gpu":app.gpu,"items":items,"desktop":app.desktop}),
    ))
}

#[derive(Deserialize)]
struct Options {
    device: Option<String>,
}

async fn convert(
    State(app): State<App>,
    Query(opts): Query<Options>,
    mut form: Multipart,
) -> Result<Json<Item>, ApiError> {
    let device = match opts.device.as_deref().unwrap_or("auto") {
        "cpu" => Device::Cpu,
        "auto" => Device::cuda_if_available(),
        "cuda" if app.gpu => Device::Cuda(0),
        _ => return Err(error(StatusCode::BAD_REQUEST, "Device unavailable.")),
    };
    let invalid = || {
        error(
            StatusCode::BAD_REQUEST,
            "Select a WAV, MP3, FLAC or OGG file up to 200 MB.",
        )
    };
    let field = form
        .next_field()
        .await
        .map_err(|_| invalid())?
        .ok_or_else(invalid)?;
    let name = field
        .file_name()
        .unwrap_or("")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_string();
    let ext = name
        .rsplit_once('.')
        .ok_or_else(invalid)?
        .1
        .to_ascii_lowercase();
    if field.name() != Some("audio") || !matches!(ext.as_str(), "wav" | "flac" | "mp3" | "ogg") {
        return Err(invalid());
    }
    let bytes = field.bytes().await.map_err(|_| invalid())?;
    if bytes.len() > 200_000_000 {
        return Err(invalid());
    }
    tokio::task::spawn_blocking(move||{
        let mut guard=match app.engine.try_lock(){
            Ok(g)=>g,
            Err(std::sync::TryLockError::Poisoned(e))=>e.into_inner(),
            Err(_)=>return Err(error(StatusCode::CONFLICT,"Another transcription is running.")),
        };
        let audio=audio::decode(bytes.to_vec(),&ext).map_err(|e|{
            eprintln!("{e}");
            error(StatusCode::BAD_REQUEST,"Use a readable mono or stereo file between 0.1 seconds and 30 minutes, up to 192 kHz.")
        })?;
        if guard.as_ref().is_none_or(|(d,_)|*d!=device){
            *guard=Some((device,model::Model::load(device).map_err(internal)?));
        }
        let (midi,notes)=transcribe::convert(&guard.as_ref().unwrap().1,&audio)
            .map_err(|e|error(StatusCode::UNPROCESSABLE_ENTITY,&e.to_string()))?;
        let id=Uuid::new_v4();
        let item=Item{id,name,notes,device:if device.is_cuda(){"cuda"}else{"cpu"}.into(),
            duration:audio.len() as f64/model::RATE as f64,
            date:SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(internal)?.as_millis() as u64};
        let path=app.history.join(id.to_string());
        std::fs::write(path.with_extension("tmp"),serde_json::to_vec(&item).map_err(internal)?).map_err(internal)?;
        std::fs::write(path.with_extension("mid"),midi).map_err(internal)?;
        std::fs::rename(path.with_extension("tmp"),path.with_extension("json")).map_err(internal)?;
        Ok(Json(item))
    }).await.map_err(internal)?
}

async fn download(State(app): State<App>, Path(id): Path<Uuid>) -> Result<Response, ApiError> {
    let path = app.history.join(id.to_string());
    let missing = |_| error(StatusCode::NOT_FOUND, "Transcription not found.");
    let item: Item = serde_json::from_slice(
        &tokio::fs::read(path.with_extension("json"))
            .await
            .map_err(missing)?,
    )
    .map_err(internal)?;
    let bytes = tokio::fs::read(path.with_extension("mid"))
        .await
        .map_err(missing)?;
    let name = item.name.rsplit_once('.').map_or("Piano", |p| p.0);
    let disposition = format!(
        "attachment; filename*=UTF-8''{}.mid",
        utf8_percent_encode(name, NON_ALPHANUMERIC)
    );
    Ok((
        [
            (header::CONTENT_TYPE, "audio/midi"),
            (header::CONTENT_DISPOSITION, &disposition),
        ],
        Body::from(bytes),
    )
        .into_response())
}

async fn delete(State(app): State<App>, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let path = app.history.join(id.to_string());
    for ext in ["mid", "json"] {
        if let Err(e) = tokio::fs::remove_file(path.with_extension(ext)).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(internal(e));
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

fn main() {
    if let Err(e) = launch() {
        rfd::MessageDialog::new()
            .set_title("Transkun UI")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Could not start Transkun UI.\n\n{e:#}"))
            .show();
        std::process::exit(1);
    }
}

fn launch() -> anyhow::Result<()> {
    tch::set_num_threads(6);
    let browser = std::env::args().any(|a| a == "--serve");
    let data = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into()))
        .join("Transkun UI");
    let history = std::env::var_os("TRANSKUN_HISTORY")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if browser {
                "history".into()
            } else {
                data.join("history")
            }
        });
    std::fs::create_dir_all(&history)?;
    let app = App {
        desktop: !browser,
        history,
        engine: Default::default(),
        gpu: tch::Cuda::is_available(),
    };
    let mut router = Router::new()
        .route("/api", get(state).merge(post(convert)))
        .route("/api/{id}", get(download).delete(delete));
    if !browser {
        router = router.route("/api/{id}/save", post(desktop::save));
    }
    let router = router
        .fallback(desktop::assets)
        .layer(DefaultBodyLimit::max(201_000_000))
        .layer(middleware::from_fn(guard))
        .with_state(app);
    let runtime = tokio::runtime::Runtime::new()?;
    if !browser {
        return desktop::open(router, runtime, data);
    }
    runtime.block_on(serve(router))
}

async fn serve(router: Router) -> anyhow::Result<()> {
    let port = std::env::var("TRANSKUN_PORT")
        .unwrap_or_else(|_| "7860".into())
        .parse::<u16>()?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let url = format!("http://127.0.0.1:{port}");
    println!("Transkun UI at {url}. Press Ctrl+C to stop.");
    if std::env::args().any(|a| a == "--open") {
        std::process::Command::new("explorer.exe")
            .arg(url)
            .spawn()?;
    }
    axum::serve(listener, router).await?;
    Ok(())
}
