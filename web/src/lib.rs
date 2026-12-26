use gloo_net::http::Request;
use serde::Deserialize;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    DragEvent, Event, File, FormData, HtmlAudioElement, HtmlDialogElement, HtmlElement,
    HtmlInputElement, HtmlSelectElement, Url,
};

thread_local! {static FILE:RefCell<Option<File>>=const{RefCell::new(None)};}
#[derive(Deserialize)]
struct Item {
    id: String,
    name: String,
    notes: usize,
    date: f64,
    device: String,
}
#[derive(Deserialize)]
struct State {
    gpu: bool,
    desktop: bool,
    items: Vec<Item>,
}
#[derive(Deserialize)]
struct Failure {
    error: String,
}

fn window() -> web_sys::Window {
    web_sys::window().unwrap()
}
fn el(selector: &str) -> HtmlElement {
    window()
        .document()
        .unwrap()
        .query_selector(selector)
        .unwrap()
        .unwrap()
        .unchecked_into()
}
fn text(selector: &str, value: &str) {
    el(selector).set_text_content(Some(value));
}
fn on(selector: &str, event: &str, f: impl FnMut(Event) + 'static) {
    let cb = Closure::<dyn FnMut(Event)>::new(f);
    el(selector)
        .add_event_listener_with_callback(event, cb.as_ref().unchecked_ref())
        .unwrap();
    cb.forget();
}
fn set_busy(busy: bool) {
    for selector in ["#device", "#run", "#clear"] {
        if busy {
            el(selector).set_attribute("disabled", "").unwrap();
        } else {
            el(selector).remove_attribute("disabled").unwrap();
        }
    }
}
fn busy() -> bool {
    el("#clear").has_attribute("disabled")
}

fn select(file: Option<File>) {
    if busy() {
        return;
    }
    el("#file")
        .unchecked_into::<HtmlInputElement>()
        .set_value("");
    text("#error", "");
    if let Some(f) = &file {
        let ext = f
            .name()
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if f.size() == 0.
            || f.size() > 200_000_000.
            || !matches!(ext.as_str(), "wav" | "flac" | "mp3" | "ogg")
        {
            text(
                "#error",
                "Choose a WAV, MP3, FLAC or OGG file up to 200 MB.",
            );
            return;
        }
    }
    let player = el("audio").unchecked_into::<HtmlAudioElement>();
    let _ = Url::revoke_object_url(&player.src());
    player.remove_attribute("src").unwrap();
    el("#empty").set_hidden(file.is_some());
    el("#selected").set_hidden(file.is_none());
    el("#download").set_hidden(true);
    el("#download").remove_attribute("href").unwrap();
    text("#progress", "");
    text("#run", "Transcribe to MIDI");
    if let Some(f) = &file {
        player.set_src(&Url::create_object_url_with_blob(f).unwrap());
        text("#filename", &f.name());
    }
    player.load();
    set_busy(false);
    FILE.set(file);
}

async fn refresh() -> Result<(), gloo_net::Error> {
    let state: State = Request::get("/api").send().await?.json().await?;
    if state.desktop {
        el("body").set_attribute("data-desktop", "").unwrap();
    }
    if state.gpu && el("#device").child_element_count() == 2 {
        el("#device")
            .insert_adjacent_html("beforeend", r#"<option value="cuda">GPU · CUDA</option>"#)
            .unwrap();
    }
    el("#recent").set_hidden(state.items.is_empty());
    let list = el("#history");
    list.set_inner_html("");
    for item in state.items {
        list.insert_adjacent_html("beforeend", &el("#row").inner_html())
            .unwrap();
        let row = list.last_element_child().unwrap();
        let get = |s| row.query_selector(s).unwrap().unwrap();
        get("b").set_text_content(Some(&item.name));
        let date =
            js_sys::Date::new(&item.date.into()).to_locale_string("en-US", &JsValue::UNDEFINED);
        get("small").set_text_content(Some(&format!(
            "{} · {} notes · {}",
            String::from(date),
            item.notes,
            item.device.to_uppercase()
        )));
        get("a")
            .set_attribute("href", &format!("/api/{}", item.id))
            .unwrap();
        get("button").set_attribute("data-id", &item.id).unwrap();
    }
    Ok(())
}
async fn load_history() {
    if refresh().await.is_err() {
        text("#error", "Cannot load history. Try restarting Transkun UI.");
    }
}
async fn remove(id: String) {
    let url = format!("/api/{id}");
    match Request::delete(&url)
        .header("X-Transkun", "local")
        .send()
        .await
    {
        Ok(response) if response.ok() => {
            if el("#download").get_attribute("href").as_ref() == Some(&url) {
                select(None);
            }
            load_history().await;
        }
        _ => text("#error", "Could not delete the file."),
    }
}

async fn upload(file: File) -> Result<(), gloo_net::Error> {
    let device = el("#device").unchecked_into::<HtmlSelectElement>().value();
    let data = FormData::new().unwrap();
    data.append_with_blob("audio", &file).unwrap();
    let response = Request::post(&format!("/api?device={device}"))
        .header("X-Transkun", "local")
        .body(data)?
        .send()
        .await?;
    if response.ok() {
        let item: Item = response.json().await?;
        text("#progress", &format!("{} notes detected", item.notes));
        el("#download")
            .set_attribute("href", &format!("/api/{}", item.id))
            .unwrap();
        el("#download").set_hidden(false);
        load_history().await;
    } else {
        let failure: Failure = response.json().await?;
        text("#error", &failure.error);
        text("#progress", "");
    }
    Ok(())
}

#[wasm_bindgen(start)]
pub fn start() {
    on("main", "click", |e| {
        if !el("body").has_attribute("data-desktop") {
            return;
        }
        let target = e.target().unwrap().unchecked_into::<web_sys::Element>();
        if let Ok(Some(link)) = target.closest("a[download]")
            && let Some(url) = link.get_attribute("href")
        {
            e.prevent_default();
            spawn_local(async move {
                text("#error", "");
                let result = Request::post(&format!("{url}/save"))
                    .header("X-Transkun", "local")
                    .send()
                    .await;
                if !result.is_ok_and(|r| r.ok()) {
                    text(
                        "#error",
                        "Could not save your MIDI file. Choose a writable folder.",
                    );
                }
            });
        }
    });
    on("#help", "click", |_| {
        el("dialog")
            .unchecked_into::<HtmlDialogElement>()
            .show_modal()
            .unwrap()
    });
    on("#choose", "click", |_| el("#file").click());
    on("#clear", "click", |_| select(None));
    on("#file", "change", |_| {
        if let Some(f) = el("#file")
            .unchecked_into::<HtmlInputElement>()
            .files()
            .and_then(|files| files.get(0))
        {
            select(Some(f));
        }
    });
    on("#zone", "dragover", |e| {
        e.prevent_default();
        if !busy() {
            let _ = el("#zone").class_list().add_1("drag");
        }
    });
    on("#zone", "dragleave", |_| {
        let _ = el("#zone").class_list().remove_1("drag");
    });
    on("#zone", "drop", |e| {
        e.prevent_default();
        let _ = el("#zone").class_list().remove_1("drag");
        if let Some(f) = e
            .unchecked_into::<DragEvent>()
            .data_transfer()
            .and_then(|d| d.files())
            .and_then(|files| files.get(0))
        {
            select(Some(f));
        }
    });
    on("#history", "click", |e| {
        if busy() {
            return;
        }
        let target = e.target().unwrap().unchecked_into::<web_sys::Element>();
        if let Ok(Some(button)) = target.closest("button[data-id]")
            && window()
                .confirm_with_message("Permanently delete this MIDI file from history?")
                .unwrap_or(false)
        {
            spawn_local(remove(button.get_attribute("data-id").unwrap()));
        }
    });
    on("#run", "click", |_| {
        if !el("#download").hidden() {
            el("#file").click();
            return;
        }
        let Some(file) = FILE.with_borrow(Clone::clone) else {
            return;
        };
        set_busy(true);
        text("#error", "");
        text("#progress", "Listening for piano notes…");
        text("#run", "Transcribing…");
        spawn_local(async move {
            if upload(file).await.is_err() {
                text("#progress", "");
                text(
                    "#error",
                    "Transcription failed. Try a shorter file or choose CPU.",
                );
            }
            set_busy(false);
            text(
                "#run",
                if el("#download").hidden() {
                    "Transcribe to MIDI"
                } else {
                    "Choose another file"
                },
            );
        });
    });
    spawn_local(load_history());
}
