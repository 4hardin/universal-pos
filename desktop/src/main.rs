#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use pos_db::Register;
use serde_json::Value;
use tauri::Manager;
mod csv;
mod output;
mod startup;

#[tauri::command]
async fn request(
    app: tauri::AppHandle,
    register: tauri::State<'_, Register>,
    action: String,
    data: Value,
) -> Result<Value, String> {
    let mut response = register
        .request(&action, data)
        .await
        .map_err(|e| match &e {
            pos_db::Error::Sql(err)
                if err
                    .as_database_error()
                    .is_some_and(|v| v.is_unique_violation()) =>
            {
                "duplicate".into()
            }
            pos_db::Error::Sql(err)
                if err
                    .as_database_error()
                    .is_some_and(|v| v.is_foreign_key_violation()) =>
            {
                "in_use".into()
            }
            _ => e.to_string(),
        })?;
    if matches!(action.as_str(), "config" | "settings_save") {
        response["policy"]["autostart"] = Value::Bool(startup::enabled());
    }
    if action == "restore" {
        // The next launch applies the verified folder while SQLite is closed.
        register.pool.close().await;
        app.exit(0);
    }
    Ok(response)
}

fn memory_target(window:&tauri::WebviewWindow,focused:bool){
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    };
    use windows::core::Interface;
    let _=window.with_webview(move|view|{
        // The COM object is accessed on WebView2's owning thread. Older runtimes
        // without this optional interface retain the default memory policy.
        unsafe{
            let Ok(core)=view.controller().CoreWebView2() else{return;};
            if let Ok(view)=core.cast::<ICoreWebView2_19>(){
                let target=if focused{COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL}else{COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW};
                let _=view.SetMemoryUsageTargetLevel(target);
            }
        }
    });
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            request,
            output::pdf,
            output::print_ticket,
            output::show_exports,
            csv::csv
        ])
        .on_window_event(|window,event|{
            if let tauri::WindowEvent::Focused(focused)=event &&
                let Some(view)=window.get_webview_window("main"){
                memory_target(&view,*focused);
            }
        })
        .setup(|app| {
            let directory = std::env::var_os("APPDATA")
                .map(std::path::PathBuf::from)
                .unwrap_or(app.path().config_dir()?)
                .join(pos_shared::APP_NAME);
            let mut register = tauri::async_runtime::block_on(Register::open(&directory))?;
            register.on_startup_setting(startup::set);
            app.manage(register);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    if let Err(err) = handle.state::<Register>().automatic_backup().await {
                        eprintln!("Scheduled backup failed ({err})");
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(300)).await;
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Unable to start Universal POS");
}
