import { useState, useEffect, useMemo, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

interface PortInfo {
  port: number;
  pid: number;
  process_name: string;
  command: string;
  protocol: string;
  user: string;
  app_name: string | null;
  app_path: string | null;
  icon_base64: string | null;
  cwd: string | null;
}

interface ProcessDetails {
  cwd: string | null;
}

interface DetailState {
  cwd: string | null;
  status: "loading" | "loaded" | "error";
}

// 翻译配置
const translations = {
  zh: {
    searchPlaceholder: "搜索端口、进程名、App 或 PID...",
    port: "端口",
    process: "进程",
    pid: "PID",
    protocol: "协议",
    user: "用户",
    appPath: "App 路径",
    workingDir: "工作目录",
    fullCommand: "完整命令",
    noPermission: "无法读取",
    terminate: "终止",
    copyPid: "复制 PID",
    copyKillCmd: "复制 kill 命令",
    copyPath: "复制路径",
    copyHintPid: "PID 已复制",
    copyHintCmd: "命令已复制",
    copyHintPath: "路径已复制",
    portOccupied: "个端口被占用",
    live: "实时",
    scanning: "扫描中...",
    noPorts: "无监听端口",
    noMatch: "未找到匹配的端口",
    loadingDetail: "加载中...",
    detailLoadFailed: "加载失败",
    confirmTitle: "确认终止进程",
    confirmBody: "即将终止：\n占用端口：",
    cancel: "取消",
    gracefulTerm: "优雅终止 (SIGTERM)",
    forceKill: "强制终止 (SIGKILL)",
    processExited: "进程已退出",
    noPermissionKill: "权限不足，无法终止进程",
    openInFinder: "点击在 Finder 中打开",
  },
  en: {
    searchPlaceholder: "Search port, process, App or PID...",
    port: "Port",
    process: "Process",
    pid: "PID",
    protocol: "Protocol",
    user: "User",
    appPath: "App Path",
    workingDir: "Working Dir",
    fullCommand: "Full Command",
    noPermission: "Unavailable",
    terminate: "Kill",
    copyPid: "Copy PID",
    copyKillCmd: "Copy kill cmd",
    copyPath: "Copy path",
    copyHintPid: "PID copied",
    copyHintCmd: "Command copied",
    copyHintPath: "Path copied",
    portOccupied: "ports in use",
    live: "live",
    scanning: "Scanning...",
    noPorts: "No listening ports",
    noMatch: "No matching ports",
    loadingDetail: "Loading...",
    detailLoadFailed: "Load failed",
    confirmTitle: "Confirm Kill Process",
    confirmBody: "About to kill:\nPort:",
    cancel: "Cancel",
    gracefulTerm: "Graceful (SIGTERM)",
    forceKill: "Force (SIGKILL)",
    processExited: "Process exited",
    noPermissionKill: "Permission denied",
    openInFinder: "Click to open in Finder",
  }
};

type Lang = "zh" | "en";

const PORT_LABELS: Record<number, { label: string; color: string }> = {
  // 开发端口 → accent teal
  3000: { label: "dev", color: "#14b8a6" },
  3001: { label: "dev", color: "#14b8a6" },
  4000: { label: "dev", color: "#14b8a6" },
  5000: { label: "dev", color: "#14b8a6" },
  5173: { label: "vite", color: "#14b8a6" },
  1420: { label: "tauri", color: "#14b8a6" },
  4983: { label: "app", color: "#14b8a6" },
  // 数据库 → 暖琥珀
  5432: { label: "postgres", color: "#a78bfa" },
  3306: { label: "mysql", color: "#a78bfa" },
  6379: { label: "redis", color: "#a78bfa" },
  27017: { label: "mongo", color: "#a78bfa" },
  // 系统/服务 → 中性灰
  80: { label: "http", color: "#7a8189" },
  443: { label: "https", color: "#7a8189" },
  22: { label: "ssh", color: "#7a8189" },
  53: { label: "dns", color: "#7a8189" },
  8000: { label: "http", color: "#7a8189" },
  8080: { label: "http", color: "#7a8189" },
  // 本地工具 → 浅金
  8642: { label: "hermes", color: "#fbbf24" },
  8648: { label: "gateway", color: "#fbbf24" },
  18789: { label: "hermes-ws", color: "#fbbf24" },
  11434: { label: "ollama", color: "#fbbf24" },
};

// 进程名 → 单字母/符号 + 颜色，比 emoji 更专业一致
function processIcon(name: string): { char: string; color: string } {
  const n = name.toLowerCase();
  if (n.includes("node")) return { char: "N", color: "#7ec699" };
  if (n.includes("bun")) return { char: "B", color: "#fbf0df" };
  if (n.includes("python") || n.includes("py")) return { char: "P", color: "#3776ab" };
  if (n.includes("ruby") || n.includes("rb")) return { char: "R", color: "#cc342d" };
  if (n.includes("java")) return { char: "J", color: "#f89820" };
  if (n.includes("go")) return { char: "G", color: "#00add8" };
  if (n.includes("postgres")) return { char: "P", color: "#336791" };
  if (n.includes("mysql")) return { char: "M", color: "#00758f" };
  if (n.includes("mongo")) return { char: "M", color: "#47a248" };
  if (n.includes("redis")) return { char: "R", color: "#dc382d" };
  if (n.includes("docker")) return { char: "D", color: "#0db7ed" };
  if (n.includes("nginx")) return { char: "N", color: "#009639" };
  if (n.includes("ssh")) return { char: "S", color: "#4d5560" };
  if (n.includes("ollama")) return { char: "O", color: "#000" };
  if (n.includes("rapportd") || n.includes("airdrop")) return { char: "◌", color: "#999" };
  return { char: "•", color: "#7a8189" };
}

// 简化路径：把 /Users/xxx 替换成 ~
function simplifyPath(p: string | null, home = "/Users/huanglei"): string {
  if (!p) return "—";
  return p.startsWith(home) ? "~" + p.slice(home.length) : p;
}

function App() {
  const [ports, setPorts] = useState<PortInfo[]>([]);
  const [search, setSearch] = useState("");
  const [loading, setLoading] = useState(true);
  const [expandedPid, setExpandedPid] = useState<number | null>(null);
  const [confirmKill, setConfirmKill] = useState<PortInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copiedHint, setCopiedHint] = useState<string | null>(null);
  const [detailsByPid, setDetailsByPid] = useState<Record<number, DetailState>>({});
  const [lang, setLang] = useState<Lang>("zh");
  
  const t = translations[lang];

  const loadPorts = useCallback(async () => {
    setLoading(true);
    try {
      const result = await invoke<PortInfo[]>("scan_ports");
      setPorts(result);
      setError(null);
    } catch (e: any) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadPorts();
    const interval = setInterval(loadPorts, 3000);
    return () => clearInterval(interval);
  }, [loadPorts]);

  useEffect(() => {
    if (expandedPid === null) return;

    const detail = detailsByPid[expandedPid];
    if (detail?.status === "loading" || detail?.status === "loaded") return;

    let cancelled = false;

    setDetailsByPid((prev) => ({
      ...prev,
      [expandedPid]: { cwd: null, status: "loading" },
    }));

    invoke<ProcessDetails>("get_process_details", { pid: expandedPid })
      .then((result) => {
        if (cancelled) return;
        setDetailsByPid((prev) => ({
          ...prev,
          [expandedPid]: { cwd: result.cwd, status: "loaded" },
        }));
      })
      .catch((e: any) => {
        if (cancelled) return;
        setError(String(e));
        setDetailsByPid((prev) => ({
          ...prev,
          [expandedPid]: { cwd: null, status: "error" },
        }));
      });

    return () => {
      cancelled = true;
    };
  }, [expandedPid, detailsByPid]);

  const filtered = useMemo(() => {
    if (!search.trim()) return ports;
    const q = search.toLowerCase();
    return ports.filter(
      (p) =>
        p.port.toString().includes(q) ||
        p.process_name.toLowerCase().includes(q) ||
        (p.app_name && p.app_name.toLowerCase().includes(q)) ||
        p.command.toLowerCase().includes(q) ||
        p.pid.toString().includes(q)
    );
  }, [ports, search]);

  const handleKill = async (port: PortInfo, force: boolean) => {
    try {
      await invoke("kill_process", { pid: port.pid, force });
      setConfirmKill(null);
      // 乐观更新：立即从列表移除
      setPorts(prev => prev.filter(p => p.pid !== port.pid));
      setDetailsByPid(prev => {
        const next = { ...prev };
        delete next[port.pid];
        return next;
      });
      // 然后后台刷新确保同步
      setTimeout(loadPorts, 500);
      setTimeout(loadPorts, 1500);
    } catch (e: any) {
      const errorMsg = String(e);
      if (errorMsg.includes("已退出")) {
        // 进程已退出，直接从列表移除
        setPorts(prev => prev.filter(p => p.pid !== port.pid));
        setDetailsByPid(prev => {
          const next = { ...prev };
          delete next[port.pid];
          return next;
        });
        setConfirmKill(null);
      } else {
        setError(errorMsg);
      }
    }
  };

  const handleCopy = (text: string, hint: string) => {
    navigator.clipboard.writeText(text);
    setCopiedHint(hint);
    setTimeout(() => setCopiedHint(null), 1500);
  };

  const handleOpenCwd = async (cwd: string) => {
    try {
      await invoke("open_in_finder", { path: cwd });
    } catch (e: any) {
      setError(String(e));
    }
  };

  const hideWindow = async () => {
    try {
      await invoke("hide_window");
    } catch (e: any) {
      console.error("hide_window failed:", e);
    }
  };

  // 点击窗口外部（失去焦点）关闭窗口
  useEffect(() => {
    const handleBlur = () => {
      hideWindow();
    };

    // 延迟 200ms 监听，避免窗口刚显示就触发
    const timer = setTimeout(() => {
      window.addEventListener('blur', handleBlur);
    }, 200);

    return () => {
      clearTimeout(timer);
      window.removeEventListener('blur', handleBlur);
    };
  }, []);

  return (
    <div className="app">
      {/* 搜索栏 */}
      <div className="search-bar">
        <span className="search-icon">⌕</span>
        <input
          type="text"
          placeholder={t.searchPlaceholder}
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          autoFocus
          className="search-input"
        />
        <button className="refresh-btn" onClick={loadPorts} title="刷新">
          ↻
        </button>
      </div>

      {/* 列表 */}
      <div className="list-container">
        {error && <div className="error-banner">⚠️ {error}</div>}
        {loading && ports.length === 0 ? (
          <div className="empty-state">
            <div className="spinner"></div>
            <div>{t.scanning}</div>
          </div>
        ) : filtered.length === 0 ? (
          <div className="empty-state">
            <div style={{ fontSize: 32, opacity: 0.3 }}>∅</div>
            <div>{search ? t.noMatch : t.noPorts}</div>
          </div>
        ) : (
          filtered.map((p) => {
            const isExpanded = expandedPid === p.pid;
            const label = PORT_LABELS[p.port];
            const detail = detailsByPid[p.pid];
            const cwd = detail?.status === "loaded" ? detail.cwd : null;
            return (
              <div key={`${p.port}-${p.pid}`} className={`port-item ${isExpanded ? "expanded" : ""}`}>
                {/* 主行 */}
                <div className="port-row" onClick={() => setExpandedPid(isExpanded ? null : p.pid)}>
                  <div className="port-row-left">
                    {p.icon_base64 ? (
                      <img src={p.icon_base64} alt={p.app_name || p.process_name} className="port-app-icon" />
                    ) : (() => {
                      const ic = processIcon(p.process_name);
                      return (
                        <span
                          className="port-icon"
                          style={{ background: `${ic.color}15`, color: ic.color, fontWeight: 600 }}
                        >
                          {ic.char}
                        </span>
                      );
                    })()}
                    <div className="port-info">
                      <div className="port-header">
                        <span className="port-number">{p.port}</span>
                        {label && (
                          <span className="port-label" style={{ color: label.color, borderColor: `${label.color}40` }}>
                            {label.label}
                          </span>
                        )}
                      </div>
                      <div className="port-process">
                        {p.app_name || p.process_name}
                        <span className="port-pid">PID {p.pid}</span>
                      </div>
                    </div>
                  </div>

                  {/* 右侧操作区：常驻终止按钮 + 展开箭头 */}
                  <div className="port-row-right">
                    <button
                      className="kill-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        setConfirmKill(p);
                      }}
                      title={t.terminate}
                    >
                      <span className="kill-icon">✕</span>
                      <span className="kill-label">{t.terminate}</span>
                    </button>
                    <span className={`chevron ${isExpanded ? "open" : ""}`}>›</span>
                  </div>
                </div>

                {/* 展开详情 */}
                {isExpanded && (
                  <div className="port-detail">
                    <div className="detail-row">
                      <span className="detail-label">{t.protocol}</span>
                      <span className="detail-value">{p.protocol}</span>
                    </div>
                    <div className="detail-row">
                      <span className="detail-label">{t.user}</span>
                      <span className="detail-value">{p.user || "—"}</span>
                    </div>
                    {p.app_path && (
                      <div className="detail-row">
                        <span className="detail-label">{t.appPath}</span>
                        <span className="detail-value detail-clickable" onClick={() => handleOpenCwd(p.app_path!)} title={t.openInFinder}>
                          {simplifyPath(p.app_path)}
                        </span>
                      </div>
                    )}
                    <div className="detail-row">
                      <span className="detail-label">{t.workingDir}</span>
                      {detail?.status === "loading" ? (
                        <span className="detail-value detail-muted">{t.loadingDetail}</span>
                      ) : detail?.status === "error" ? (
                        <span className="detail-value detail-muted">{t.detailLoadFailed}</span>
                      ) : cwd ? (
                        <span className="detail-value detail-clickable" onClick={() => handleOpenCwd(cwd)} title={t.openInFinder}>
                          {simplifyPath(cwd)}
                          <span className="open-folder-icon"> ↗</span>
                        </span>
                      ) : (
                        <span className="detail-value detail-muted">{t.noPermission}</span>
                      )}
                    </div>
                    {p.command && (
                      <div className="detail-row detail-row-col">
                        <span className="detail-label">{t.fullCommand}</span>
                        <div className="detail-command" title={p.command}>
                          {p.command}
                        </div>
                      </div>
                    )}

                    <div className="detail-actions">
                      <button className="action-btn" onClick={() => handleCopy(String(p.pid), t.copyHintPid)}>
                        {t.copyPid}
                      </button>
                      <button className="action-btn" onClick={() => handleCopy(`kill -9 ${p.pid}`, t.copyHintCmd)}>
                        {t.copyKillCmd}
                      </button>
                      {cwd && (
                        <button className="action-btn" onClick={() => handleCopy(cwd, t.copyHintPath)}>
                          {t.copyPath}
                        </button>
                      )}
                    </div>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* 状态栏 */}
      <div className="status-bar">
        <span>{ports.length} {t.portOccupied}</span>
        {copiedHint && <span className="copied-hint">✓ {copiedHint}</span>}
        <button 
          className="lang-btn" 
          onClick={() => setLang(lang === "zh" ? "en" : "zh")}
          title="切换语言"
        >
          {lang === "zh" ? "EN" : "中"}
        </button>
        <span className="status-dot-live"></span>
        <span style={{ color: "var(--text-quaternary)" }}>{t.live}</span>
      </div>

      {/* 确认弹窗 */}
      {confirmKill && (
        <div className="modal-overlay" onClick={() => setConfirmKill(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <div className="modal-title">⚠️ {t.confirmTitle}</div>
            <div className="modal-body">
              {lang === "zh" ? "即将终止：" : "About to kill:"}<br />
              <code>{confirmKill.app_name || confirmKill.process_name}</code> (PID {confirmKill.pid})<br />
              {lang === "zh" ? "占用端口：" : "Port:"}<code>{confirmKill.port}</code>
            </div>
            <div className="modal-actions">
              <button className="action-btn" onClick={() => setConfirmKill(null)}>
                {t.cancel}
              </button>
              <button className="action-btn" onClick={() => handleKill(confirmKill, false)}>
                {t.gracefulTerm}
              </button>
              <button className="action-btn danger" onClick={() => handleKill(confirmKill, true)}>
                {t.forceKill}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default App;
