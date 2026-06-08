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

  const loadPorts = useCallback(async () => {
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
      setTimeout(loadPorts, 500);
    } catch (e: any) {
      setError(String(e));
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
          placeholder="搜索端口、进程名、App 或 PID..."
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
            <div>扫描中...</div>
          </div>
        ) : filtered.length === 0 ? (
          <div className="empty-state">
            <div style={{ fontSize: 32, opacity: 0.3 }}>∅</div>
            <div>{search ? "未找到匹配的端口" : "无监听端口"}</div>
          </div>
        ) : (
          filtered.map((p) => {
            const isExpanded = expandedPid === p.pid;
            const label = PORT_LABELS[p.port];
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
                      title="终止进程"
                    >
                      <span className="kill-icon">✕</span>
                      <span className="kill-label">终止</span>
                    </button>
                    <span className={`chevron ${isExpanded ? "open" : ""}`}>›</span>
                  </div>
                </div>

                {/* 展开详情 */}
                {isExpanded && (
                  <div className="port-detail">
                    <div className="detail-row">
                      <span className="detail-label">协议</span>
                      <span className="detail-value">{p.protocol}</span>
                    </div>
                    <div className="detail-row">
                      <span className="detail-label">用户</span>
                      <span className="detail-value">{p.user || "—"}</span>
                    </div>
                    {p.app_path && (
                      <div className="detail-row">
                        <span className="detail-label">App 路径</span>
                        <span className="detail-value detail-clickable" onClick={() => handleOpenCwd(p.app_path!)} title="点击在 Finder 中显示">
                          {simplifyPath(p.app_path)}
                        </span>
                      </div>
                    )}
                    <div className="detail-row">
                      <span className="detail-label">工作目录</span>
                      {p.cwd ? (
                        <span className="detail-value detail-clickable" onClick={() => handleOpenCwd(p.cwd!)} title="点击在 Finder 中打开">
                          {simplifyPath(p.cwd)}
                          <span className="open-folder-icon"> ↗</span>
                        </span>
                      ) : (
                        <span className="detail-value detail-muted">无权限读取</span>
                      )}
                    </div>
                    {p.command && (
                      <div className="detail-row detail-row-col">
                        <span className="detail-label">完整命令</span>
                        <div className="detail-command" title={p.command}>
                          {p.command}
                        </div>
                      </div>
                    )}

                    {/* 次要操作 */}
                    <div className="detail-actions">
                      <button className="action-btn" onClick={() => handleCopy(String(p.pid), "PID 已复制")}>
                        复制 PID
                      </button>
                      <button className="action-btn" onClick={() => handleCopy(`kill -9 ${p.pid}`, "命令已复制")}>
                        复制 kill 命令
                      </button>
                      {p.cwd && (
                        <button className="action-btn" onClick={() => handleCopy(p.cwd!, "路径已复制")}>
                          复制路径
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
        <span>{ports.length} 个端口被占用</span>
        {copiedHint && <span className="copied-hint">✓ {copiedHint}</span>}
        <span className="status-dot-live"></span>
        <span style={{ color: "var(--text-quaternary)" }}>实时</span>
      </div>

      {/* 确认弹窗 */}
      {confirmKill && (
        <div className="modal-overlay" onClick={() => setConfirmKill(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <div className="modal-title">⚠️ 确认终止进程</div>
            <div className="modal-body">
              即将终止：<br />
              <code>{confirmKill.app_name || confirmKill.process_name}</code> (PID {confirmKill.pid})<br />
              占用端口：<code>{confirmKill.port}</code>
            </div>
            <div className="modal-actions">
              <button className="action-btn" onClick={() => setConfirmKill(null)}>
                取消
              </button>
              <button className="action-btn" onClick={() => handleKill(confirmKill, false)}>
                优雅终止 (SIGTERM)
              </button>
              <button className="action-btn danger" onClick={() => handleKill(confirmKill, true)}>
                强制终止 (SIGKILL)
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default App;
