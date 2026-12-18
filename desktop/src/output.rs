use base64::{Engine, engine::general_purpose::STANDARD};
use pos_db::Register;
use pos_shared::Policy;
use serde_json::json;
use std::{
    fs,
    io::Write,
    net::{SocketAddr, TcpStream},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{State, WebviewWindow};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{ICoreWebView2_7, ICoreWebView2PrintSettings},
    PrintToPdfCompletedHandler,
};
use windows::{
    Win32::Graphics::Printing::*,
    core::{HSTRING, Interface, PCWSTR, PWSTR, w},
};

async fn authorize(register: &Register, kind: &str) -> Result<Policy, String> {
    let value = register
        .request("export_check", json!({"kind":kind}))
        .await
        .map_err(|e| e.to_string())?;
    serde_json::from_value(value).map_err(|_| "invalid".into())
}

pub fn filename(register: &Register, kind: &str, ext: &str) -> Result<std::path::PathBuf, String> {
    if !matches!(kind, "receipt" | "report" | "payroll") || !matches!(ext, "csv" | "pdf") {
        return Err("invalid".into());
    }
    let root = register.exports();
    fs::create_dir_all(&root).map_err(|_| "storage")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "storage")?
        .as_micros();
    Ok(root.join(format!("{kind}-{stamp}.{ext}")))
}

#[tauri::command]
pub async fn show_exports(register: State<'_, Register>, kind: String) -> Result<(), String> {
    let path = if kind == "backup" {
        register
            .request("backups", json!({"limit":1}))
            .await
            .map_err(|e| e.to_string())?;
        register.backup_path()
    } else {
        authorize(&register, &kind).await?;
        register.exports()
    };
    fs::create_dir_all(&path).map_err(|_| "storage")?;
    let explorer = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("storage")?)
        .join("explorer.exe");
    std::process::Command::new(explorer)
        .arg(path)
        .spawn()
        .map_err(|_| "storage")?;
    Ok(())
}

#[tauri::command]
pub async fn pdf(
    window: WebviewWindow,
    register: State<'_, Register>,
    kind: String,
) -> Result<String, String> {
    authorize(&register, &kind).await?;
    let path = filename(&register, &kind, "pdf")?;
    let out = path.clone();
    let (sender, receiver) = tokio::sync::oneshot::channel::<bool>();
    window
        .with_webview(move |view| {
            // WebView2 COM objects are created and accessed on the window's STA thread.
            // The callback owns its sender until the runtime has finished writing.
            unsafe {
                let Ok(base) = view.controller().CoreWebView2() else {
                    return;
                };
                let Ok(engine) = base.cast::<ICoreWebView2_7>() else {
                    return;
                };
                let callback = PrintToPdfCompletedHandler::create(Box::new(move |result, ok| {
                    let _ = sender.send(ok && result.is_ok());
                    Ok(())
                }));
                let filename = HSTRING::from(out.as_os_str());
                let _ =
                    engine.PrintToPdf(&filename, None::<&ICoreWebView2PrintSettings>, &callback);
            }
        })
        .map_err(|_| "print_failed")?;
    let finished = tokio::time::timeout(Duration::from_secs(90), receiver).await;
    if !matches!(finished, Ok(Ok(true))) || !path.is_file() {
        return Err("print_failed".into());
    }
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn print_ticket(
    register: State<'_, Register>,
    pixels: String,
    width: u16,
    height: u16,
) -> Result<(), String> {
    let prefs = authorize(&register, "receipt").await?;
    if pixels.len() > 2_000_000
        || width != if prefs.receipt_width == 58 { 384 } else { 576 }
        || !(1..=16000).contains(&height)
    {
        return Err("print_failed".into());
    }
    let bitmap = STANDARD.decode(pixels).map_err(|_| "print_failed")?;
    let payload = raster(width, height, &bitmap).ok_or("print_failed")?;
    tokio::task::spawn_blocking(move || match prefs.printer.as_str() {
        "network" => {
            let ip = prefs
                .destination
                .parse::<std::net::Ipv4Addr>()
                .map_err(|_| "printer_address")?;
            if !ip.is_private() && !ip.is_link_local() {
                return Err("printer_address");
            }
            let address = SocketAddr::from((ip, 9100));
            let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(4))
                .map_err(|_| "print_failed")?;
            stream
                .set_write_timeout(Some(Duration::from_secs(10)))
                .map_err(|_| "print_failed")?;
            stream.write_all(&payload).map_err(|_| "print_failed")
        }
        "usb" => raw_print(&prefs.destination, &payload),
        _ => Err("invalid"),
    })
    .await
    .map_err(|_| "print_failed")?
    .map_err(String::from)
}

// Only a bounded monochrome raster is accepted from the UI. The host owns the ESC/POS bytes.
fn raster(width: u16, height: u16, pixels: &[u8]) -> Option<Vec<u8>> {
    let stride = usize::from(width / 8);
    if stride == 0 || pixels.len() != stride * usize::from(height) {
        return None;
    }
    let mut result = vec![0x1b, 0x40];
    for band in pixels.chunks(stride * 256) {
        let lines = (band.len() / stride) as u16;
        result.extend_from_slice(&[0x1d, 0x76, 0x30, 0x00]);
        result.extend_from_slice(&(stride as u16).to_le_bytes());
        result.extend_from_slice(&lines.to_le_bytes());
        result.extend_from_slice(band);
    }
    result.extend_from_slice(&[10, 10, 10, 0x1d, 0x56, 1]);
    Some(result)
}

fn raw_print(device: &str, bytes: &[u8]) -> Result<(), &'static str> {
    if device.is_empty() || device.contains(['\\', '/', '\0']) {
        return Err("printer_address");
    }
    let device: Vec<_> = device.encode_utf16().chain([0]).collect();
    let mut printer = PRINTER_HANDLE::default();
    // All strings are NUL-terminated and remain alive until the spooler returns.
    // Winspool receives a read-only buffer with a checked length. Always close the handle.
    unsafe {
        OpenPrinterW(PCWSTR(device.as_ptr()), &mut printer, None).map_err(|_| "print_failed")?;
        let info = DOC_INFO_1W {
            pDocName: PWSTR(w!("Universal POS").as_ptr().cast_mut()),
            pOutputFile: PWSTR::null(),
            pDatatype: PWSTR(w!("RAW").as_ptr().cast_mut()),
        };
        let mut success = false;
        if StartDocPrinterW(printer, 1, &info) != 0 {
            if StartPagePrinter(printer).as_bool() {
                let mut written = 0;
                success = WritePrinter(
                    printer,
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                    &mut written,
                )
                .as_bool()
                    && written as usize == bytes.len();
                success &= EndPagePrinter(printer).as_bool();
            }
            success &= EndDocPrinter(printer).as_bool();
        }
        let _ = ClosePrinter(printer);
        if success { Ok(()) } else { Err("print_failed") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raster_uses_valid_band_lengths() {
        assert!(raster(384, 10, &[0; 50]).is_none());
        let data = raster(384, 257, &vec![0; 48 * 257]).unwrap();
        assert_eq!(&data[2..10], &[29, 118, 48, 0, 48, 0, 0, 1]);
        let next = 10 + 48 * 256;
        assert_eq!(&data[next..next + 8], &[29, 118, 48, 0, 48, 0, 1, 0]);
    }
}
