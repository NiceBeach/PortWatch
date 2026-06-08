use base64::Engine;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, State, WebviewWindow,
};

#[derive(Serialize, Clone, Debug)]
pub struct PortInfo {
    pub port: u32,
    pub pid: u32,
    pub process_name: String,
    pub command: String,
    pub protocol: String,
    pub user: String,
    pub app_name: Option<String>,
    pub app_path: Option<String>,
    pub icon_base64: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Clone, Default)]
struct ProcInfo {
    exec_path: Option<String>,
    app_path: Option<String>,
    app_name: Option<String>,
    icon_base64: Option<String>,
    cwd: Option<String>,
    command: String,
}

// 图标缓存：app_path -> base64 png
pub struct IconCache(pub Mutex<HashMap<String, Option<String>>>);

/// 扫描所有监听端口（在专用线程跑，避免阻塞 Tauri 主线程 / 与 rayon 死锁）
#[tauri::command]
async fn scan_ports(cache: State<'_, IconCache>) -> Result<Vec<PortInfo>, String> {
    // 把图标缓存先 clone 一份，传给阻塞线程使用
    let cached_icons: HashMap<String, Option<String>> = {
        let map = cache.0.lock().unwrap();
        map.clone()
    };

    // 阻塞工作放到独立线程，避免阻塞 Tauri 的异步运行时
    let (new_ports, fresh_icons) = tokio::task::spawn_blocking(move || {
        do_scan_ports(&cached_icons)
    })
    .await
    .map_err(|e| format!("scan task panicked: {}", e))?
    .map_err(|e| e)?;

    // 回写新提取的图标到缓存
    {
        let mut map = cache.0.lock().unwrap();
        for (app_path, icon) in fresh_icons {
            map.entry(app_path).or_insert(icon);
        }
    }

    Ok(new_ports)
}

/// 实际扫描逻辑（同步、在独立线程里执行）
fn do_scan_ports(
    cached_icons: &HashMap<String, Option<String>>,
) -> Result<(Vec<PortInfo>, Vec<(String, Option<String>)>), String> {
    // === 第 1 步：单次 lsof 拿到所有端口的基础信息 ===
    let output = Command::new("lsof")
        .args(["-iTCP", "-sTCP:LISTEN", "-P", "-n", "-F", "pcnL"])
        .output()
        .map_err(|e| format!("lsof failed: {}", e))?;

    let text = String::from_utf8_lossy(&output.stdout);

    #[derive(Default)]
    struct RawPort {
        port: u32,
        pid: u32,
        process_name: String,
        user: String,
    }

    let mut raw_ports: Vec<RawPort> = Vec::new();
    let mut current_pid: u32 = 0;
    let mut current_cmd = String::new();
    let mut current_user = String::new();

    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let (tag, val) = line.split_at(1);
        match tag {
            "p" => current_pid = val.parse().unwrap_or(0),
            "c" => current_cmd = val.to_string(),
            "L" => current_user = val.to_string(),
            "n" => {
                if let Some(port_str) = val.rsplit(':').next() {
                    if let Ok(port) = port_str.parse::<u32>() {
                        raw_ports.push(RawPort {
                            port,
                            pid: current_pid,
                            process_name: current_cmd.clone(),
                            user: current_user.clone(),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    // === 第 2 步：去重 PID，并发查询每个 PID 的辅助信息 ===
    let unique_pids: HashSet<u32> = raw_ports.iter().map(|p| p.pid).collect();
    let pid_list: Vec<u32> = unique_pids.into_iter().collect();

    let pid_info_map: HashMap<u32, ProcInfo> = pid_list
        .par_iter()
        .map(|&pid| {
            let mut info = ProcInfo::default();
            info.command = get_full_command(pid);
            info.exec_path = get_executable_path(pid);
            info.cwd = get_cwd(pid);

            if let Some(ref ep) = info.exec_path {
                info.app_path = find_app_bundle(ep);
            }

            if let Some(ref ap) = info.app_path {
                info.app_name = Path::new(ap)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string());

                if let Some(cached) = cached_icons.get(ap) {
                    info.icon_base64 = cached.clone();
                } else {
                    info.icon_base64 = extract_icon(ap);
                }
            }

            (pid, info)
        })
        .collect();

    // 收集新提取出来的图标，给主线程回写缓存
    let mut fresh_icons: Vec<(String, Option<String>)> = Vec::new();
    for info in pid_info_map.values() {
        if let Some(ref ap) = info.app_path {
            if !cached_icons.contains_key(ap) {
                fresh_icons.push((ap.clone(), info.icon_base64.clone()));
            }
        }
    }

    // === 第 4 步：组装结果 ===
    let mut ports: Vec<PortInfo> = raw_ports
        .into_iter()
        .map(|rp| {
            let info = pid_info_map.get(&rp.pid).cloned().unwrap_or_default();
            PortInfo {
                port: rp.port,
                pid: rp.pid,
                process_name: rp.process_name,
                command: info.command,
                protocol: "TCP".to_string(),
                user: rp.user,
                app_name: info.app_name,
                app_path: info.app_path,
                icon_base64: info.icon_base64,
                cwd: info.cwd,
            }
        })
        .collect();

    ports.sort_by_key(|p| p.port);
    ports.dedup_by(|a, b| a.port == b.port && a.pid == b.pid);

    Ok((ports, fresh_icons))
}

/// 获取进程完整命令
fn get_full_command(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    let output = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "command="])
        .output();
    match output {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => String::new(),
    }
}

/// 获取进程的可执行文件路径
/// 用 ps -p PID -o comm= 输出完整可执行路径，比 lsof -d txt 准确
/// （lsof -d txt 在 macOS 上第一个文本段往往是 loginwindow，不是真实可执行文件）
fn get_executable_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let output = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() || !path.contains('/') {
        None
    } else {
        Some(path)
    }
}

/// 从可执行文件路径向上找 .app bundle
fn find_app_bundle(exec_path: &str) -> Option<String> {
    let mut path = PathBuf::from(exec_path);
    while let Some(parent) = path.parent() {
        if let Some(name) = parent.file_name().and_then(|n| n.to_str()) {
            if name.ends_with(".app") {
                return Some(parent.to_string_lossy().to_string());
            }
        }
        path = parent.to_path_buf();
        if path.parent().is_none() {
            break;
        }
    }
    None
}

/// 从缓存获取图标
fn get_icon_cached(app_path: &str, cache: &State<IconCache>) -> Option<String> {
    {
        let map = cache.0.lock().ok()?;
        if let Some(v) = map.get(app_path) {
            return v.clone();
        }
    }

    let icon = extract_icon(app_path);

    if let Ok(mut map) = cache.0.lock() {
        map.insert(app_path.to_string(), icon.clone());
    }

    icon
}

/// 从 .app bundle 提取图标并转 base64 PNG
fn extract_icon(app_path: &str) -> Option<String> {
    let info_plist = format!("{}/Contents/Info.plist", app_path);

    // 用 defaults 读 Info.plist 拿到 CFBundleIconFile
    let output = Command::new("defaults")
        .args(["read", &info_plist, "CFBundleIconFile"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut icon_name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if icon_name.is_empty() {
        return None;
    }
    // 补上 .icns 后缀
    if !icon_name.ends_with(".icns") && !icon_name.contains('.') {
        icon_name.push_str(".icns");
    }

    let icns_path = format!("{}/Contents/Resources/{}", app_path, icon_name);
    if !Path::new(&icns_path).exists() {
        // 兜底：试试同名 .icns
        let alt = format!("{}/Contents/Resources/{}.icns", app_path, icon_name);
        if !Path::new(&alt).exists() {
            return None;
        }
    }

    // 用 sips 转 PNG 到临时文件
    let tmp_png = std::env::temp_dir().join(format!(
        "portwatch_icon_{}.png",
        Path::new(app_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .replace(' ', "_")
    ));

    let sips_result = Command::new("sips")
        .args([
            "-s", "format", "png",
            "-z", "64", "64",
            &icns_path,
            "--out", tmp_png.to_str()?,
        ])
        .output()
        .ok()?;

    if !sips_result.status.success() {
        return None;
    }

    let png_bytes = std::fs::read(&tmp_png).ok()?;
    let _ = std::fs::remove_file(&tmp_png);

    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    Some(format!("data:image/png;base64,{}", b64))
}

/// 获取进程的工作目录（cwd）
/// macOS 上用 lsof -p PID -F n -d cwd 获取
fn get_cwd(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let output = Command::new("lsof")
        .args(["-p", &pid.to_string(), "-F", "n", "-d", "cwd"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if line.starts_with('n') && line.len() > 1 {
            return Some(line[1..].to_string());
        }
    }
    None
}

/// 杀进程
#[tauri::command]
fn kill_process(pid: u32, force: bool) -> Result<(), String> {
    let signal = if force { "-9" } else { "-15" };
    let output = Command::new("kill")
        .args([signal, &pid.to_string()])
        .output()
        .map_err(|e| format!("kill failed: {}", e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("kill failed: {}", err));
    }
    Ok(())
}

/// 在 Finder 中打开目录
#[tauri::command]
fn open_in_finder(path: String) -> Result<(), String> {
    Command::new("open")
        .arg(&path)
        .output()
        .map_err(|e| format!("open failed: {}", e))?;
    Ok(())
}

/// 隐藏主窗口
#[tauri::command]
fn hide_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 切换主窗口可见性
#[tauri::command]
fn toggle_window(window: WebviewWindow) -> Result<(), String> {
    if window.is_visible().unwrap_or(false) {
        window.hide().map_err(|e| e.to_string())?;
    } else {
        window.show().map_err(|e| e.to_string())?;
        window.set_focus().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(IconCache(Mutex::new(HashMap::new())))
        .invoke_handler(tauri::generate_handler![
            scan_ports,
            kill_process,
            toggle_window,
            open_in_finder,
            hide_window
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let quit = MenuItem::with_id(app, "quit", "退出 PortWatch", true, None::<&str>)?;
            let show = MenuItem::with_id(app, "show", "显示窗口", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;

            let _tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => {
                        app.exit(0);
                    }
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        position,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            if window.is_visible().unwrap_or(false) {
                                let _ = window.hide();
                            } else {
                                let _ = window.set_position(tauri::PhysicalPosition::new(
                                    position.x - 200.0,
                                    position.y + 8.0,
                                ));
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    }
                })
                .build(app)?;

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
