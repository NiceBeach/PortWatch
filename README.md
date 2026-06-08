# PortWatch

> macOS 端口监控工具 - 一眼看完所有端口

![screenshot](./docs/screenshot.png)

## ✨ 功能

- 📊 **实时端口列表** - 自动刷新，3秒一次
- 🎯 **智能识别应用** - 显示真实 App 图标和名称
- 💀 **一键终止进程** - 每行右侧常驻终止按钮
- 📁 **工作目录查看** - 点击在 Finder 打开
- 🔍 **快速搜索** - 按端口、进程名、PID 过滤
- 📋 **便捷操作** - 复制 PID、kill 命令、路径

## 📥 安装

### 方式 1：DMG 安装（推荐）

下载 [最新版 DMG](https://github.com/NiceBeach/PortWatch/releases/latest)，双击安装。

### 方式 2：ZIP 解压

下载 `PortWatch-macos.zip`，解压后拖到 Applications。

### ⚠️ macOS 安全提示

首次打开可能提示"无法验证开发者"，解决方法：

**方法 1：右键打开**
```
右键点击 PortWatch.app → 选择"打开" → 点击"打开"确认
```

**方法 2：终端命令**
```bash
xattr -cr /Applications/PortWatch.app
```

**方法 3：系统设置**
```
系统偏好设置 → 安全性与隐私 → 通用 → 仍要打开
```

## 🎮 使用

1. 安装后打开，菜单栏右上角会出现眼睛图标 👁️
2. 点击图标展开面板，查看所有监听端口
3. 点击某行查看详情（工作目录、完整命令）
4. 点击"终止"按钮可杀掉占用端口的进程
5. 点击面板外任意位置自动收起

## 🛠️ 从源码构建

```bash
# 安装依赖
bun install

# 开发模式
bun run tauri dev

# 构建
bun run tauri build
```

## 📝 技术栈

- [Tauri v2](https://tauri.app/) - Rust + Web 前端
- [React 19](https://react.dev/) - UI 框架
- [Geist](https://vercel.com/font) + [JetBrains Mono](https://www.jetbrains.com/lp/mono/) - 字体
- [Rayon](https://docs.rs/rayon/) - Rust 并发

## 📄 License

MIT © 2024
