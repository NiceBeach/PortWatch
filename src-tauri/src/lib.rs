use base64::Engine;
use libc::uid_t;
use libproc::{
    bsd_info::BSDInfo,
    file_info::{pidfdinfo, ListFDs, ProcFDType},
    net_info::{SocketFDInfo, SocketInfoKind, TcpSIState},
    proc_pid::{listpidinfo, pidinfo, pidpath},
    processes::{pids_by_type, ProcFilter},
};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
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

#[derive(Serialize, Clone, Debug)]
pub struct ProcessDetails {
    pub cwd: Option<String>,
}

#[derive(Clone, Default)]
struct ProcInfo {
    exec_path: Option<String>,
    app_path: Option<String>,
    app_name: Option<String>,
    icon_base64: Option<String>,
    command: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum IconCacheEntry {
    Pending,
    Ready(Option<String>),
}

// 图标缓存：app_path -> 提取状态
#[derive(Clone)]
pub struct IconCache(Arc<Mutex<HashMap<String, IconCacheEntry>>>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_icon_for_scan_returns_cached_icon_without_queueing() {
        let cached_icons = HashMap::from([(
            "/Applications/Test.app".to_string(),
            IconCacheEntry::Ready(Some("data:image/png;base64,abc".to_string())),
        )]);
        let mut missing_icons = Vec::new();

        let icon = resolve_icon_for_scan(
            "/Applications/Test.app",
            &cached_icons,
            &mut missing_icons,
        );

        assert_eq!(icon, Some("data:image/png;base64,abc".to_string()));
        assert!(missing_icons.is_empty());
    }

    #[test]
    fn resolve_icon_for_scan_queues_missing_icon_without_blocking_scan() {
        let cached_icons = HashMap::new();
        let mut missing_icons = Vec::new();

        let icon = resolve_icon_for_scan(
            "/Applications/Test.app",
            &cached_icons,
            &mut missing_icons,
        );

        assert_eq!(icon, None);
        assert_eq!(missing_icons, vec!["/Applications/Test.app".to_string()]);
    }

    #[test]
    fn parse_ps_command_line_preserves_spaces_in_command() {
        let line = "31303 /Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper (Plugin) --type=utility";

        let parsed = parse_ps_command_line(line);

        assert_eq!(
            parsed,
            Some((
                31303,
                "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper (Plugin) --type=utility".to_string()
            ))
        );
    }

    #[test]
    fn decode_network_port_handles_big_endian_layout() {
        assert_eq!(decode_network_port(0x901f), 8080);
        assert_eq!(decode_network_port(0x5000), 80);
    }
}

/// 扫描所有监听端口（在专用线程跑，避免阻塞 Tauri 主线程 / 与 rayon 死锁）
#[tauri::command]
async fn scan_ports(cache: State<'_, IconCache>) -> Result<Vec<PortInfo>, String> {
    // 把图标缓存先 clone 一份，传给阻塞线程使用
    let cached_icons: HashMap<String, IconCacheEntry> = {
        let map = cache.0.lock().unwrap();
        map.clone()
    };

    // 阻塞工作放到独立线程，避免阻塞 Tauri 的异步运行时
    let (new_ports, missing_icons) = tokio::task::spawn_blocking(move || {
        do_scan_ports(&cached_icons)
    })
    .await
    .map_err(|e| format!("scan task panicked: {}", e))?
    .map_err(|e| e)?;

    let mut queued_icons = Vec::new();
    {
        let mut map = cache.0.lock().unwrap();
        for app_path in missing_icons {
            if !map.contains_key(&app_path) {
                map.insert(app_path.clone(), IconCacheEntry::Pending);
                queued_icons.push(app_path);
            }
        }
    }

    if !queued_icons.is_empty() {
        let icon_cache = cache.inner().clone();
        tokio::task::spawn_blocking(move || {
            for app_path in queued_icons {
                let icon = extract_icon(&app_path);
                if let Ok(mut map) = icon_cache.0.lock() {
                    map.insert(app_path, IconCacheEntry::Ready(icon));
                }
            }
        });
    }

    Ok(new_ports)
}

/// 实际扫描逻辑（同步、在独立线程里执行）
/// 性能优化：一次性批量查询，减少子进程调用
fn do_scan_ports(
    cached_icons: &HashMap<String, IconCacheEntry>,
) -> Result<(Vec<PortInfo>, Vec<String>), String> {
    let start = std::time::Instant::now();
    
    let raw_ports = collect_listening_ports_native()?;

    // === 第 2 步：去重 PID，并发查询每个 PID 的辅助信息 ===
    let unique_pids: HashSet<u32> = raw_ports.iter().map(|p| p.pid).collect();
    let pid_list: Vec<u32> = unique_pids.into_iter().collect();

    let ps_command_map = get_ps_command_bulk(&pid_list);

    let pid_info_map: HashMap<u32, ProcInfo> = pid_list
        .par_iter()
        .map(|&pid| {
            let mut info = ProcInfo::default();

            if let Some(command) = ps_command_map.get(&pid) {
                info.command = command.clone();
            }
            info.exec_path = get_executable_path(pid);

            if let Some(ref ep) = info.exec_path {
                info.app_path = find_app_bundle(ep);
            }

            if let Some(ref ap) = info.app_path {
                info.app_name = Path::new(ap)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string());

                let mut missing_icons = Vec::new();
                info.icon_base64 = resolve_icon_for_scan(ap, cached_icons, &mut missing_icons);
            }

            (pid, info)
        })
        .collect();

    let mut missing_icons: Vec<String> = Vec::new();
    for info in pid_info_map.values() {
        if let Some(ref ap) = info.app_path {
            let _ = resolve_icon_for_scan(ap, cached_icons, &mut missing_icons);
        }
    }
    missing_icons.sort();
    missing_icons.dedup();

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
                cwd: None,
            }
        })
        .collect();

    ports.sort_by_key(|p| p.port);
    ports.dedup_by(|a, b| a.port == b.port && a.pid == b.pid);

    eprintln!("📊 scan_ports 耗时: {:?}", start.elapsed());

    Ok((ports, missing_icons))
}

#[derive(Default)]
struct RawPort {
    port: u32,
    pid: u32,
    process_name: String,
    user: String,
}

fn collect_listening_ports_native() -> Result<Vec<RawPort>, String> {
    let pids = pids_by_type(ProcFilter::All).map_err(|e| e.to_string())?;

    let nested: Vec<Vec<RawPort>> = pids
        .par_iter()
        .map(|&pid| collect_pid_listening_ports(pid))
        .collect();

    let mut raw_ports = nested.into_iter().flatten().collect::<Vec<_>>();
    raw_ports.sort_by_key(|p| (p.port, p.pid));
    raw_ports.dedup_by(|a, b| a.port == b.port && a.pid == b.pid);
    Ok(raw_ports)
}

fn collect_pid_listening_ports(pid: u32) -> Vec<RawPort> {
    let Ok(bsd_info) = pidinfo::<BSDInfo>(pid as i32, 0) else {
        return Vec::new();
    };

    let Ok(fds) = listpidinfo::<ListFDs>(pid as i32, bsd_info.pbi_nfiles as usize) else {
        return Vec::new();
    };

    let process_name = c_char_buf_to_string(&bsd_info.pbi_name)
        .or_else(|| c_char_buf_to_string(&bsd_info.pbi_comm))
        .unwrap_or_default();
    let user = username_from_uid(bsd_info.pbi_uid).unwrap_or_else(|| bsd_info.pbi_uid.to_string());

    let mut ports = Vec::new();

    for fd in fds {
        if !matches!(ProcFDType::from(fd.proc_fdtype), ProcFDType::Socket) {
            continue;
        }

        let Ok(socket) = pidfdinfo::<SocketFDInfo>(pid as i32, fd.proc_fd) else {
            continue;
        };

        if !matches!(SocketInfoKind::from(socket.psi.soi_kind), SocketInfoKind::Tcp) {
            continue;
        }

        let tcp_info = unsafe { socket.psi.soi_proto.pri_tcp };
        if !matches!(TcpSIState::from(tcp_info.tcpsi_state), TcpSIState::Listen) {
            continue;
        }

        let port = decode_network_port(tcp_info.tcpsi_ini.insi_lport);
        if port == 0 {
            continue;
        }

        ports.push(RawPort {
            port: port as u32,
            pid,
            process_name: process_name.clone(),
            user: user.clone(),
        });
    }

    ports
}

fn decode_network_port(raw_port: i32) -> u16 {
    let raw = raw_port as u16;
    raw.rotate_left(8)
}

fn c_char_buf_to_string(buf: &[i8]) -> Option<String> {
    if buf.is_empty() || buf[0] == 0 {
        return None;
    }

    let ptr = buf.as_ptr();
    let c_str = unsafe { CStr::from_ptr(ptr) };
    Some(c_str.to_string_lossy().to_string())
}

fn username_from_uid(uid: uid_t) -> Option<String> {
    let mut pwd = unsafe { std::mem::zeroed::<libc::passwd>() };
    let mut result = std::ptr::null_mut();
    let mut buffer = vec![0u8; 4096];

    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            &mut pwd,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut result,
        )
    };

    if rc != 0 || result.is_null() {
        return None;
    }

    let name_ptr = unsafe { (*result).pw_name };
    if name_ptr.is_null() {
        return None;
    }

    let c_str = unsafe { CStr::from_ptr(name_ptr) };
    Some(c_str.to_string_lossy().to_string())
}

fn resolve_icon_for_scan(
    app_path: &str,
    cached_icons: &HashMap<String, IconCacheEntry>,
    missing_icons: &mut Vec<String>,
) -> Option<String> {
    match cached_icons.get(app_path) {
        Some(IconCacheEntry::Ready(icon)) => icon.clone(),
        Some(IconCacheEntry::Pending) => None,
        None => {
            missing_icons.push(app_path.to_string());
            None
        }
    }
}

/// 批量获取完整命令，减少子进程开销
fn get_ps_command_bulk(pids: &[u32]) -> HashMap<u32, String> {
    if pids.is_empty() {
        return HashMap::new();
    }

    let pid_arg = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");

    let output = Command::new("ps")
        .args(["-p", &pid_arg, "-o", "pid=", "-o", "command="])
        .output()
        .ok();

    let mut map = HashMap::new();

    let Some(output) = output else {
        return map;
    };

    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }

        let Some((pid, command)) = parse_ps_command_line(trimmed) else {
            continue;
        };
        map.insert(pid, command);
    }

    map
}

fn parse_ps_command_line(line: &str) -> Option<(u32, String)> {
    let first_gap = line.find(char::is_whitespace)?;
    let pid = line[..first_gap].trim().parse().ok()?;
    let command = line[first_gap..].trim_start().to_string();

    Some((pid, command))
}

fn get_executable_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    pidpath(pid as i32).ok()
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

    let mut icns_path = format!("{}/Contents/Resources/{}", app_path, icon_name);
    if !Path::new(&icns_path).exists() {
        // 兜底：试试同名 .icns
        let alt = format!("{}/Contents/Resources/{}.icns", app_path, icon_name);
        if !Path::new(&alt).exists() {
            return None;
        }
        icns_path = alt;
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

fn get_cwd(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let output = Command::new("lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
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

#[tauri::command]
fn get_process_details(pid: u32) -> ProcessDetails {
    ProcessDetails { cwd: get_cwd(pid) }
}

/// 杀进程（智能判断进程状态）
#[tauri::command]
fn kill_process(pid: u32, force: bool) -> Result<(), String> {
    // 先检查进程是否存在
    let check = Command::new("ps")
        .args(["-p", &pid.to_string()])
        .output();

    match check {
        Ok(output) => {
            if !output.status.success() {
                // 进程已经不存在
                return Err(format!("进程 {} 已退出", pid));
            }
        }
        Err(e) => {
            return Err(format!("检查进程失败: {}", e));
        }
    }

    // 进程存在，执行 kill
    let signal = if force { "-9" } else { "-15" };
    let output = Command::new("kill")
        .args([signal, &pid.to_string()])
        .output()
        .map_err(|e| format!("kill failed: {}", e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        // 可能是权限不足
        if err.contains("Operation not permitted") {
            return Err(format!("权限不足，无法终止进程 {}", pid));
        }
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
        .manage(IconCache(Arc::new(Mutex::new(HashMap::new()))))
        .invoke_handler(tauri::generate_handler![
            scan_ports,
            get_process_details,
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
