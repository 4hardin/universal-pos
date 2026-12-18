use serde_json::Value;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name=transactionToken)]
    pub fn token() -> String;
    #[wasm_bindgen(js_name=paymentPreview)]
    pub fn preview(label: &str, value: &str);
    #[wasm_bindgen(catch, js_name=invokeRegister)]
    async fn request(action: &str, json: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_name=registerForm)]
    pub fn read_form(target: &web_sys::Element) -> String;

    #[wasm_bindgen(js_name=registerClock)]
    pub fn local_time(time: f64) -> String;

    #[wasm_bindgen(js_name=registerListen)]
    pub fn listen(callback: JsValue);

    #[wasm_bindgen(js_name=registerDialog)]
    pub fn dialog(show: bool);

    #[wasm_bindgen(js_name=registerTheme)]
    pub fn set_theme(language: &str, rtl: bool, theme: &str, appearance: &str);

    #[wasm_bindgen(js_name=focusControl)]
    pub fn focus(selector: &str);
    #[wasm_bindgen(js_name=selectSearch)]
    pub fn select_search();
    #[wasm_bindgen(js_name=currentSearch)]
    pub fn current_search(query: &str) -> bool;
    #[wasm_bindgen(js_name=keepFormState)]
    pub fn keep_form_state();
    #[wasm_bindgen(js_name=isDarkTheme)]
    pub fn dark_theme() -> bool;

    #[wasm_bindgen(js_name=toggleSecret)]
    pub fn reveal(target: &web_sys::Element);
}

pub async fn invoke(action: &str, data: Value) -> Result<Value, String> {
    let response = request(action, &data.to_string())
        .await
        .map_err(|e| e.as_string().unwrap_or_else(|| "database".into()))?;
    serde_json::from_str(&response.as_string().unwrap_or_default()).map_err(|_| "invalid".into())
}

pub fn form(el: &web_sys::Element) -> Value {
    serde_json::from_str(&read_form(el)).unwrap_or_default()
}

pub fn today() -> String {
    local_time(0.0).chars().take(10).collect()
}
