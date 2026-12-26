use super::{ApiError, App, Item, error, internal};
use anyhow::Context;
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Path, State},
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use std::path::PathBuf;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::{Icon, WindowBuilder},
};
use tokio::runtime::Runtime;
use tower::ServiceExt;
use uuid::Uuid;
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

pub async fn assets(uri: Uri) -> Response {
    let (mime, bytes): (&str, &'static [u8]) = match uri.path() {
        "/" | "/index.html" => (
            "text/html; charset=utf-8",
            include_bytes!("../static/index.html"),
        ),
        "/style.css" => ("text/css", include_bytes!("../static/style.css")),
        "/piano.svg" => ("image/svg+xml", include_bytes!("../static/piano.svg")),
        "/pkg/ui.js" => ("text/javascript", include_bytes!("../web/pkg/ui.js")),
        "/pkg/ui_bg.wasm" => ("application/wasm", include_bytes!("../web/pkg/ui_bg.wasm")),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response()
}

pub async fn save(State(app): State<App>, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let source = app.history.join(id.to_string());
    let meta = tokio::fs::read(source.with_extension("json"))
        .await
        .map_err(internal)?;
    let item: Item = serde_json::from_slice(&meta).map_err(internal)?;
    let base = item.name.rsplit_once('.').map_or("Piano", |p| p.0);
    let name = base.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let bytes = tokio::fs::read(source.with_extension("mid"))
        .await
        .map_err(internal)?;
    let destination = tokio::task::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title("Save MIDI")
            .add_filter("MIDI file", &["mid"])
            .set_file_name(format!("{name}.mid"))
            .save_file()
    })
    .await
    .map_err(internal)?;
    if let Some(path) = destination {
        tokio::fs::write(path, bytes).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not save the file.",
            )
        })?;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub fn open(router: Router, runtime: Runtime, data: PathBuf) -> anyhow::Result<()> {
    let events = EventLoop::new();
    let rgba = image::load_from_memory(include_bytes!("../packaging/transkun.ico"))?.into_rgba8();
    let (w, h) = rgba.dimensions();
    let icon = Icon::from_rgba(rgba.into_raw(), w, h)?;
    let window = WindowBuilder::new()
        .with_title("Transkun UI")
        .with_window_icon(Some(icon))
        .with_inner_size(LogicalSize::new(980., 800.))
        .with_min_inner_size(LogicalSize::new(420., 520.))
        .build(&events)?;
    let mut context = WebContext::new(Some(data.join("WebView")));
    let worker = runtime.handle().clone();
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_background_color((245, 247, 251, 255))
        .with_navigation_handler(|url| {
            matches!(
                url.as_str(),
                "http://transkun.desktop.invalid/" | "transkun://desktop.invalid/"
            )
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_asynchronous_custom_protocol("transkun".into(), move |_, mut request, reply| {
            let router = router.clone();
            worker.spawn(async move {
                // Wry resolves this origin in-process. No TCP listener is created.
                if request.uri().host() != Some("desktop.invalid") {
                    reply.respond(
                        wry::http::Response::builder()
                            .status(403)
                            .body(Vec::new())
                            .unwrap(),
                    );
                    return;
                }
                request
                    .headers_mut()
                    .insert(header::HOST, header::HeaderValue::from_static("localhost"));
                let response = router.oneshot(request.map(Body::from)).await.unwrap();
                let (parts, body) = response.into_parts();
                let bytes = to_bytes(body, 32 * 1024 * 1024).await.unwrap_or_default();
                reply.respond(wry::http::Response::from_parts(parts, bytes.to_vec()));
            });
        })
        .with_url("transkun://desktop.invalid/")
        .build(&window)
        .context("Check that Microsoft Edge WebView2 Runtime is installed.")?;
    events.run(move |event, _, control| {
        let _keep_alive = (&window, &view, &runtime, &context);
        *control = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control = ControlFlow::Exit;
        }
    })
}
