<div align="center">

# silkpad

**面向 Linux / Wayland / Hyprland 的类 macOS 苹果妙控板驱动、丝滑连续手势引擎与现代图形前端配置工具。**

[![CI](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml/badge.svg)](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ZGZ713912/silkpad?color=00d2ff)](https://github.com/ZGZ713912/silkpad/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-1.80%2B-orange.svg)](https://www.rust-lang.org/)
[![Wayland / Hyprland](https://img.shields.io/badge/Wayland-Hyprland%201%3A1-00d2ff.svg)](adapters/hyprland/README.md)

*简体中文* | [English](README.en.md)

</div>

---

**silkpad** 绕过 `libinput` 源码中写死的手势死区与延迟，用 Rust 直接读取并解析 Linux `evdev` 多点触控（Protocol B）原始数据流。它提供 **亚毫米零死区防静抖双指滚动**、**类 macOS 高阻尼惯性与抬手末端防突冲**、**亚毫秒三指拖移**、**原生 1:1 跟手 Hyprland 工作区切换**，以及深度集成进 [Quickshell（`illogical-impulse`）](adapters/quickshell-ii/README.md) 的仿 macOS 图形化触控板设置界面与独立 [Tauri + Svelte Studio](studio/) 调试工具。

> **为什么需要 silkpad？**
> `fusuma`、`touchegg`、`libinput-gestures` 等传统工具工作在 `libinput` 之上。在它们收到事件前，`libinput` 已经吞掉了最初 1.5–5 mm 的位移、等待了 80–180 ms 判别手势并硬锁滚轴 100 ms。**silkpad** 在 `evdev` 层重建整条触控管线，在蓝牙 ~90 Hz 报告率下端到端处理延迟仅 **~5–12 µs（p50）**。

---

## 核心特性

- **零死区滚动 + One-Euro 防静抖** — 融合自适应 One-Euro 滤波与符号抵消微颤门限（约 `0.28 mm` 破冰）：双指静止轻放时彻底零抖动，慢速微推无跳变丝滑起步，柔和角向辅助避免 100 ms 硬锁轴卡顿。
- **macOS 高阻尼惯性 + 抬手末端防突冲** — 维护 `110 ms` 滚动速度环形窗口，抬手时自动剔除最后 `22 ms` 指腹剥离电容畸变帧并取中位数启动，采用指数粘滞阻尼 + Coulomb 干摩擦复合衰减；落指瞬间零延迟刹车。
- **macOS S 曲线指针加速** — 纯函数单调速度增益曲线，慢速像素级精准、快甩轻松跨屏，支持点击防抖与物理按压指法（单指左键 / 双指右键 / 三指中键）。
- **亚毫秒三指拖移（含 macOS Drag Lock 换手续拖）** — 约 `1.0 mm` 立即接管拖拽，抬手后提供可调换手续拖宽限期（默认 `320 ms`），彻底替代高延迟的 `fusuma + ydotool`。
- **丝滑 1:1 多指手势引擎（3 / 4 / 5 指）** — 通过径向半径变化比与运动相干性精准区分平行滑动与大拇指固定的 4/5 指捏合/张开；支持快甩速度提交、迟落指平滑升级与抬手防抖保护。
- **双通道输出（Hyprland 原生插件 + `uinput` 自动兜底）** — 通过 [`libsilkpad_hyprland.so`](adapters/hyprland/README.md) 直注 Hyprland 的 `CInputManager` 与 `CUnifiedWorkspaceSwipeGesture`，提供原生 `WL_POINTER_AXIS_SOURCE_FINGER` 滚动、任意指数的 1:1 跟手切工作区与 Wayland 捏合缩放；插件未加载时无缝降级至 `uinput` 虚拟指针/键盘 + Hyprland 直连 IPC。
- **分应用规则与原子热重载 TOML** — 实时监听 Hyprland 活跃窗口 `class`，支持针对不同应用（如 `firefox|zen|chromium`）覆盖专属手势规则，自动持久化至 `~/.config/silkpad/config.toml`。
- **Quickshell `ii` 原生设置前端 + 独立 Studio** — 直接在 `illogical-impulse` 设置的 **「触控板」** 页面内提供 1:1 实时妙控板触点画布、物理手感滑块与类 macOS 手势预设面板；同时保留独立 Tauri + Svelte 录制回放分析器 `silkpad-studio`。

---

## 方案对比

| 能力项 | `libinput` + `fusuma` / `touchegg` | **silkpad** |
| :--- | :---: | :---: |
| 双指滚动起步死区 | ~1.5 mm + 100 ms 硬锁轴 | **~0.28 mm**（One-Euro + 柔和轴向辅助） |
| 抬手末端抖动防突冲 | 无 | **支持**（剔除末帧畸变 + 中位数启动） |
| 双指静止防抖 | 固定死区 | **自适应 One-Euro + 符号抵消门限** |
| 三指拖移延迟 | 高（libinput 80 ms + 外部子进程） | **< 1 ms** + macOS 换手续拖宽限期 |
| 1:1 跟手切换工作区 | 受限于合成器固定配置 | **任意指数 1:1 跟手**（Hyprland 原生插件） |
| 4/5 指捏合与滑动区分 | 死板 / 易被滑动抢占 | **径向比 + 相干性动态判别** |
| 图形化配置前端 | 手改 YAML | **Quickshell `ii` 原生设置页 + 实时触控画布** |
| 端到端处理延迟（MT1 蓝牙） | ~10–80 ms | **~5–12 µs（p50）** |

---

## 系统架构

```text
/dev/input/eventN (Apple Magic Trackpad / MT Protocol B)
        │  EVIOCGRAB（进程退出或崩溃时内核自动释放，永不卡死）
        ▼
┌──────────────────────────────────────────────────────────────────────┐
│                         silkpadd (Rust 守护进程)                      │
│  evdev MT-B + SYN_DROPPED 重同步 ─▶ PalmFilter ─▶ One-Euro 识别管线   │
│  (macOS S 曲线 · 零死区滚动+高阻尼惯性 · 三指拖移 · 多指滑/捏 · 规则) │
└──────────────┬───────────────────────────────────────┬───────────────┘
               │                                       │
   $XDG_RUNTIME_DIR/silkpad-hypr.sock      $XDG_RUNTIME_DIR/silkpad.sock
        (原生合成器直连通道)                    (JSON-RPC 2.0, 权限 0600)
               │                                       │
     ┌─────────┴──────────┐               ┌────────────┼────────────┐
     ▼                    ▼               ▼            ▼            ▼
Hyprland 原生插件     uinput 兜底通道  Quickshell ii  silkpadctl  silkpad-studio
(libsilkpad_         (虚拟指针/键盘 +  (ii 触控板设置  (CLI +       (Tauri 2 +
 hyprland.so)         Hyprland IPC)    + 实时触点画布)  JSON-RPC 桥) Svelte 5 录制)
 1:1 工作区/捏合/滚动
```

### 仓库目录说明

| 路径 | 职责 |
| :--- | :--- |
| [`crates/silkpad-core`](crates/silkpad-core) | 纯算法核心（无 IO）：几何标定、二维掌触过滤、macOS 加速曲线、One-Euro 滚动与高阻尼惯性、多指连续手势状态机、JSONL 录制与统计。 |
| [`crates/silkpad-input`](crates/silkpad-input) | `evdev` Protocol B 状态机、`SYN_DROPPED` 重同步、`CLOCK_MONOTONIC` 单调时钟、Apple 设备 Profile。 |
| [`crates/silkpad-rules`](crates/silkpad-rules) | 原子化 TOML 配置（`~/.config/silkpad/config.toml`）、类 macOS 默认预设、分应用窗口匹配引擎。 |
| [`crates/silkpad-output`](crates/silkpad-output) | `uinput` 高精度滚轮虚拟指针与虚拟键盘、Hyprland 直连 IPC 与活跃窗口监听、原生插件桥接服务端。 |
| [`crates/silkpad-proto`](crates/silkpad-proto) | 版本化 JSON-RPC 2.0 通信协议（`PROTOCOL_VERSION = 1`）。 |
| [`crates/silkpadd`](crates/silkpadd) | 低延迟后台守护进程，支持蓝牙休眠/断连自动重连、120 Hz 惯性滴答循环与并发 IPC 服务。 |
| [`crates/silkpadctl`](crates/silkpadctl) | 命令行工具（`list` / `watch` / `record` / `replay` / `stats` / `status` / `config` / `enable` / `reset-config` / `bridge`）。 |
| [`adapters/hyprland`](adapters/hyprland) | Hyprland 原生 C++ 插件（`libsilkpad_hyprland.so`），直接注入 `CInputManager` 与 `CUnifiedWorkspaceSwipeGesture`。 |
| [`adapters/quickshell-ii`](adapters/quickshell-ii) | Quickshell `illogical-impulse` 原生 Material 3 触控板设置页（`TrackpadConfig.qml`）与响应式服务（`Silkpad.qml`）。 |
| [`studio`](studio) | 独立 Tauri 2 + Svelte 5 触控录制回放与调试前端。 |
| [`dist`](dist) | 一键源码安装脚本（`install.sh`）、发行打包脚本（`package-release.sh`）、`systemd --user` 单元与 `udev` 规则。 |

---

## 支持硬件

| 设备 | USB / 蓝牙 ID | 物理尺寸 | 状态 |
| :--- | :---: | :---: | :--- |
| **Apple Magic Trackpad 1** | `05ac:030e` | 132 × 112 mm（16 slots） | **主力目标 — 已完成真机校准与实测** |
| **Apple Magic Trackpad 2** | `05ac:0265` | 160 × 114 mm | 内置 Profile（压感支持规划中） |
| **Apple Magic Trackpad (USB-C)** | `05ac:0324` | 160 × 114 mm | 内置 Profile（压感支持规划中） |
| **其他 Linux 多点触控板** | 任意 | 自动读取内核 `absinfo` | 通用支持（MT Protocol B） |

---

## 快速安装

### 方式一：直接下载 Release 发行包（无需安装 Rust）

前往 [GitHub Releases](https://github.com/ZGZ713912/silkpad/releases) 下载最新 `silkpad-v*-x86_64-linux-gnu.tar.gz`：

```bash
tar -xzf silkpad-v0.1.0-x86_64-linux-gnu.tar.gz
cd silkpad-v0.1.0-x86_64-linux-gnu
./install-release.sh
```

> 若系统装有 Hyprland 头文件，`install-release.sh` 会顺带为当前本机 Hyprland ABI 编译安装 `libsilkpad_hyprland.so`；Hyprland `0.57.2` 用户也可直接下载 Release 中的预编译插件包。

### 方式二：从源码一键编译安装

前置依赖：Rust `1.80+`、输入设备读权限（加入 `input` 组或安装 [`dist/70-silkpad.rules`](dist/70-silkpad.rules)）；可选 Hyprland 头文件与 Quickshell `ii`。

```bash
git clone https://github.com/ZGZ713912/silkpad.git
cd silkpad
./dist/install.sh
```

### 启动服务与加载 Hyprland 原生 1:1 插件

```bash
# 启动并设为开机自启
systemctl --user enable --now silkpad.service

# 加载 Hyprland 原生 1:1 插件（可选，不加载会自动走 uinput 兜底）
hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so

# 查看实时运行状态与微秒级延迟遥测
silkpadctl status
```

如需 Hyprland 启动时自动加载原生插件，在 `~/.config/hypr/custom/execs.conf` 中添加：

```ini
exec-once = hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so
```

> **从 `fusuma` / `libinput-gestures` 迁移？**
> 确认 `silkpad` 体验正常后，可直接停用旧服务避免多余进程：
> `systemctl --user disable --now fusuma.service`

### 挂载 Quickshell `ii` 触控板设置页

详细步骤见 [`adapters/quickshell-ii/README.md`](adapters/quickshell-ii/README.md)：在 `~/.config/quickshell/ii/settings.qml` 的 `pages` 数组中注册一行 `TrackpadConfig.qml`，即可在 `ii` 设置左侧栏打开 **「触控板」**，享受实时多指预览画布与四栏仿 macOS 配置界面。

---

## 默认类 macOS 手势速查

所有手势、物理参数与应用覆盖规则均可在 `ii` 设置页或 `~/.config/silkpad/config.toml` 中实时修改：

| 手势 | 默认动作 |
| :--- | :--- |
| **单指移动 / 轻点 / 按压** | macOS S 曲线光标 / 左键点击 |
| **双指滑动** | 零死区自然滚动 + 高阻尼惯性滑行（落指即停） |
| **双指轻点 / 双指按压** | 右键点击 |
| **双指轻点两下** | 智能缩放（切换 Hyprland 光标缩放） |
| **双指捏合 / 张开** | 原生 Wayland 捏合缩放（`uinput` 模式自动回退 `Ctrl +/-`） |
| **三指拖移** | 亚毫秒 macOS 三指拖拽窗口与选字（含 `320 ms` 换手续拖宽限） |
| **三指轻点 / 三指按压** | 中键点击 |
| **四指左右滑** | **1:1 跟手切换工作区** |
| **四指上滑 / 下滑** | 调度中心 / `ii` 窗口总览（`search.workspacesToggle`）/ 切换全屏 |
| **四指捏合 / 张开** | 应用启动台（`search.toggle`）/ 右侧控制中心（`sidebarRight.toggle`） |
| **五指捏合 / 张开** | 电源与会话菜单（`session.toggle`）/ 切换顶部状态栏（`bar.toggle`） |

*（在设置页关闭「三指拖移」后，即可启用三指轻扫手势，例如前进/后退或切换标签页。）*

---

## CLI 手册（`silkpadctl`）

```bash
silkpadctl list                     # 枚举已连接的多点触控板
silkpadctl status [--json]          # 查看守护进程状态、输出通道、Hz、p50/p99 延迟与最近手势
silkpadctl config                   # 输出当前生效的完整 JSON 配置
silkpadctl reset-config             # 一键恢复类 macOS 默认配置
silkpadctl enable false             # 暂停接管并瞬间释放触控板归还 libinput
silkpadctl enable true              # 恢复接管
silkpadctl watch [--json]           # 实时打印标定后的触点帧（mm）
silkpadctl record -n "test" -t 10   # 录制原始触控数据为 JSONL 供离线回归测试
silkpadctl replay recordings/*.jsonl
silkpadctl stats recordings/*.jsonl # 统计报告率、帧间隔抖动与触点面积分布
silkpadctl bridge --fps 45          # stdin/stdout JSON-RPC 2.0 双向桥（供 Quickshell ii 使用）
```

---

## 安全与一键回滚

- **绝不卡死设备**：`EVIOCGRAB` 绑定在守护进程 fd 上，无论是正常停止、`Ctrl-C`、`SIGKILL` 还是在 `ii` 设置页关闭总开关，内核都会立即将触控板控制权归还 `libinput`。
- **最小权限通信**：Unix Socket 位于 `$XDG_RUNTIME_DIR`，权限 `0600`（仅当前用户可访问，不开任何网络端口）。
- **随时一键停用**：
  ```bash
  systemctl --user stop silkpad.service
  hyprctl plugin unload ~/.local/lib/silkpad/libsilkpad_hyprland.so
  ```

---

## 开发与测试

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
make -C adapters/hyprland
```

独立 Tauri + Svelte Studio 调试前端：

```bash
cd studio && pnpm install && pnpm tauri dev
```

---

## 开源协议

双许可 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)，可任选其一。
