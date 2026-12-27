<div align="center">

# silkpad

**面向 Linux / Wayland / Hyprland 的类 macOS 苹果妙控板驱动、丝滑连续手势引擎与现代图形配置前端。**

[![CI](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml/badge.svg)](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-1.80%2B-orange.svg)](https://www.rust-lang.org/)
[![Wayland / Hyprland](https://img.shields.io/badge/Wayland-Hyprland%201%3A1-00d2ff.svg)](adapters/hyprland/README.md)

[English](README.md) | *简体中文*

</div>

---

**silkpad** 绕过 `libinput` 源码中写死的手势死区与延迟，用 Rust 直接解析 Linux `evdev` 多点触控（Protocol B）原始数据流，实现 **近零死区无抖动双指滚动**、**类 macOS 高阻尼惯性与离手防突冲**、**亚毫秒三指拖移**、**原生 1:1 跟手 Hyprland 工作区切换**，并提供深度融入 [Quickshell (`illogical-impulse`)](adapters/quickshell-ii/README.md) 的仿 macOS 设置界面与独立的 [Tauri + Svelte Studio](studio/) 调试工具。

> **为什么需要 silkpad？**
> `fusuma`、`touchegg`、`libinput-gestures` 都工作在 `libinput` 之上，在它们收到事件前，`libinput` 已经吞掉了最初 1.5–5 mm 位移、等待了 80–180 ms 手势判别并硬锁滚轴 100 ms。**silkpad** 在 `evdev` 层重建整条触控管线，在蓝牙 ~90 Hz 报告率下端到端处理延迟仅 **~5–12 µs（p50）**。

---

## 核心特性

- **零死区平滑滚动 + One-Euro 防静抖**：自适应 One-Euro 滤波叠加符号抵消微颤门限（约 `0.28 mm` 破冰），双指静止放置时彻底零抖动、慢速微推无跳变丝滑起步，柔和角向辅助避免 100 ms 硬锁轴卡顿。
- **macOS 高阻尼惯性 + 抬手末端防突冲**：维护 `110 ms` 速度窗口，抬手时自动剔除最后 `22 ms` 电容离手畸变帧并取中位数启动，采用指数粘滞阻尼 + Coulomb 干摩擦复合衰减，落指即停、收尾厚实不发飘。
- **macOS S 曲线指针加速**：纯函数单调速度增益曲线，低速像素级精准、快甩轻松跨屏，支持物理按压指法（单指左键 / 双指右键 / 三指中键）与点击防抖。
- **亚毫秒三指拖移（支持换手续拖 Drag Lock）**：类似 macOS 辅助功能的三指拖移窗口与选文本，约 `1 mm` 即刻触发，默认 `320 ms` 抬手续拖宽限期，彻底告别 `fusuma + ydotool` 的卡顿与延迟。
- **丝滑 1:1 多指手势引擎（3/4/5 指）**：基于指间径向半径变化比与运动相干性精准区分平行滑动与大拇指固定的 4/5 指捏合/张开；支持快速轻甩速度提交、迟落指平滑升级与抬手防抖保护。
- **双通道输出（Hyprland 原生插件 + `uinput` 自动兜底）**：加载 [`libsilkpad_hyprland.so`](adapters/hyprland/README.md) 后通过 `CUnifiedWorkspaceSwipeGesture` 与 `CInputManager` 实现真正 1:1 跟手切工作区、原生 `finger` 滚动源与 Wayland 捏合缩放；插件未加载时无缝降级到 `uinput` 虚拟指针/键盘 + Hyprland 直连 IPC。
- **分应用规则与热重载 TOML**：实时监听 Hyprland 活跃窗口 `class`，支持为特定应用（如 `firefox|zen|chromium`）覆盖专属手势，所有修改原子化持久化至 `~/.config/silkpad/config.toml`。
- **Quickshell `ii` 原生设置页 + 独立 Studio**：在 `illogical-impulse` 设置中内置类 macOS「触控板」页面，顶部带 1:1 实时多指接触椭圆与运动尾迹画布，所有物理滑块与手势预设拖动即生效。

---

## 支持硬件

| 设备 | VID:PID | 物理尺寸 | 状态 |
| :--- | :---: | :---: | :--- |
| **Apple Magic Trackpad 1** | `05ac:030e` | 132 × 112 mm（16 slots） | **主力目标 — 已完成实机校准与验证** |
| **Apple Magic Trackpad 2** | `05ac:0265` | 160 × 114 mm | 内置 Profile |
| **Apple Magic Trackpad (USB-C)** | `05ac:0324` | 160 × 114 mm | 内置 Profile |
| **通用多点触控板** | 任意 | 自动从内核 `absinfo` 标定 | 通用支持（MT Protocol B） |

---

## 快速安装与使用

```bash
git clone https://github.com/ZGZ713912/silkpad.git
cd silkpad
./dist/install.sh
```

`dist/install.sh` 会自动完成：
1. 编译安装 release 版 `silkpadd` / `silkpadctl` 到 `~/.local/bin`
2. 检测到 Hyprland 头文件时自动编译安装原生插件 `libsilkpad_hyprland.so` 到 `~/.local/lib/silkpad`
3. 安装 `systemd --user` 服务 `silkpad.service`
4. 检测到 `~/.config/quickshell/ii` 时自动部署 `Silkpad.qml` 与 `TrackpadConfig.qml`

启动服务与加载 Hyprland 原生 1:1 插件：

```bash
systemctl --user enable --now silkpad.service
hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so
silkpadctl status
```

如需开机自动加载 Hyprland 插件，在 `~/.config/hypr/custom/execs.conf` 添加：

```ini
exec-once = hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so
```

Quickshell `ii` 设置页挂载说明见 [`adapters/quickshell-ii/README.md`](adapters/quickshell-ii/README.md)。

---

## 默认类 macOS 手势一览

| 手势 | 默认动作（可在 `ii` 设置页可视化修改） |
| :--- | :--- |
| **双指滑动** | 零死区自然滚动 + 高阻尼惯性滑行（落指即停） |
| **双指捏合 / 双指双击** | 原生 Wayland 缩放 / 智能缩放 |
| **三指拖移** | 即时三指拖拽窗口与选字（含 `320 ms` 换手续拖宽限） |
| **四指左右滑** | **1:1 跟手切换工作区** |
| **四指上滑 / 下滑** | 窗口总览（`search.workspacesToggle`）/ 切换全屏 |
| **四指捏合 / 张开** | 应用启动台（`search.toggle`）/ 右侧控制中心（`sidebarRight.toggle`） |
| **五指捏合 / 张开** | 电源会话菜单（`session.toggle`）/ 切换顶部状态栏（`bar.toggle`） |

---

## 安全与一键回滚

- `EVIOCGRAB` 绑定在守护进程 fd 上，任何退出、崩溃或在界面中关闭总开关都会由内核瞬间归还设备控制权给 `libinput`。
- 一键停用：
  ```bash
  systemctl --user stop silkpad.service
  hyprctl plugin unload ~/.local/lib/silkpad/libsilkpad_hyprland.so
  ```

## 开源协议

双许可 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)。
