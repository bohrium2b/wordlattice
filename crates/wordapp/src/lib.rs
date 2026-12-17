//! Word Lattice user interface, shared by the desktop and web applications.

pub mod app;
pub mod icons;
pub mod state;
pub mod theme;
pub mod widgets;

pub use app::WordApp;

/// Browser entry point called by `web/index.html` once the wasm module is loaded.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start(canvas_id: &str) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast as _;

    console_error_panic_hook::set_once();

    let window = web_sys::window()
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("Word Lattice needs a browser window"))?;
    let document = window
        .document()
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("Word Lattice needs a document"))?;
    let canvas = document
        .get_element_by_id(canvas_id)
        .ok_or_else(|| {
            wasm_bindgen::JsValue::from_str(&format!("Canvas #{canvas_id} was not found"))
        })?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| wasm_bindgen::JsValue::from_str("The canvas element has the wrong type"))?;

    let runner = eframe::WebRunner::new();
    runner
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|cc| Ok(Box::new(WordApp::new(cc)))),
        )
        .await
}
