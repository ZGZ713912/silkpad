# silkpad — 项目计划与开发约定（Agent 文档）

> 本文档是项目的单一计划来源，供后续 agent / 开发者直接接手。
> 它沉淀了前期调研、所有已定技术决策、P0–P6 完整路线图、当前进度与横切约定。
> 更新规则：阶段状态变化和决策变更时同步更新本文档。

---

## 1. 项目概览

**一句话定位**：Linux 上的 mac 级触控板体验——零死区两指滚动、惯性滑行、1:1 多指手势、BetterTouchTool 式的图形化配置器。

**架构原则**：后端（`silkpadd`）是产品本体；studio 前端、CLI、合成器插件都只是同一套 API 的客户端。后端不依赖任何 GUI，没有前端时改 TOML 即可使用。

```
/dev/input/eventN ──grab──▶ silkpadd（Rust 后端核心）
                             tracker → recognisers → rule engine
                             │ JSON-RPC 2.0 over $XDG_RUNTIME_DIR/silkpad.sock (0600)
          ┌──────────────────┼───────────────────┐
   合成器适配器          silkpad-studio       silkpadctl
   ├ Hyprland 插件(P3)   (Tauri2+Svelte,      (CLI)
   ├ uinput 兜底(P1)      X11/Wayland 通用)
   └ 以后：niri/KWin/X11
```

**仓库**：`~/Documents/workspace/silkpad` → <https://github.com/ZGZ713912/silkpad>（公开）

---

## 2. 背景诊断：为什么 libinput 手感差

基于 libinput 1.32.0 源码逐条核实（不是猜测）：

| 现象 | 根源 | 源码位置 |
|---|---|---|
| 两指放下后有死区，然后跳变 | 手势状态 UNKNOWN，需移动超过 `min_move = 1.5mm`（每多一指 +0.5mm）才判定为滚动，判定前零输出、判定后一次性吐出 | `src/evdev-mt-touchpad-gestures.c:1374` |
| 小幅/斜向滑动被吃掉、一顿一顿 | 轴锁定：沿某方向持续约 100ms 才锁轴，之前按斜率把另一轴清零 | `tp_gesture_apply_scroll_constraints()`（同文件，`ACTIVE_THRESHOLD=100ms`） |
| 手势启动前有额外延迟 | hold 计时器 40ms / 180ms、双指区分 100/150/300ms | `evdev-mt-touchpad-gestures.c:36-41` |
| 三指更钝 | 三指滑动 vs 拖拽区分：多等 80ms、5mm | `DRAG_3FG_OR_SWIPE_*`（同文件 41、45 行） |

**结论**：这些阈值写死在源码里，libinput 故意不开放配置，上游也不会接受"全部可调"的修改。因此必须在 libinput 之外自建处理层——这就是 silkpad。

### 现有替代方案评估（均不可行）

| 方案 | 作用层 | 为何不够 |
|---|---|---|
| libinput-gestures / fusuma / touchegg | 读 libinput 输出再触发快捷键 | 死区在上游已造成，无法消除，且延迟更高 |
| InputActions（有 Hyprland 插件） | libinput 之上做手势→动作映射 | 同上，拿到的已是阈值处理后的数据 |
| hyprgrass | 触摸屏 | 不适用 |
| xf86-input-mtrack | 自己处理触控绕过 libinput | 仅 X11，Wayland 不可用 |
| 给 libinput 打补丁改阈值 | 直接改 | 能救急，但影响所有触控板、维护成本高；上游不收 |

---

## 3. 硬件事实：Magic Trackpad 1（主目标）

- 蓝牙 `05ac:030e`，走 `hid_magicmouse` 驱动，节点 `/dev/input/event23`。
- 内核 absinfo 实测：16 slots；`ABS_X` res=46、`ABS_Y` res=45，量程约 6076×5021 单位；换算物理尺寸 132×112mm（与 libinput 一致，几何换算正确性有单测锚定）。
- 上报轴：`SLOT / TRACKING_ID / POSITION_X/Y / TOUCH_MAJOR / MINOR / ORIENTATION`。
- **没有 `ABS_PRESSURE`** → 无法感知按压力度。
- **限制（out of scope）**：无 Force Touch、无 Taptic 震动 → "用力点按查词"和震动反馈做不了；tip-tap（指尖轻点）用接触面积 `touch_major` 变化近似。
- 预留 profile：MT2 `0265`、MT3 `0324`（带压感，未实测）；其他触控板走通用识别（需 MT 坐标+tracking_id+slot，且非 `INPUT_PROP_DIRECT`）。

---

## 4. 已定技术决策

| 决策项 | 结论 | 备注 |
|---|---|---|
| 后端语言 | **Rust** | evdev/uinput 生态成熟，利于重放测试 |
| 前端 | **Tauri 2 + Svelte 5**，仅配置和预览，不做托盘常驻 | X11/Wayland 通用；P2 起接入 |
| 开源协议 | **MIT OR Apache-2.0 双许可** | 已放 LICENSE-MIT / LICENSE-APACHE |
| API | **JSON-RPC 2.0 over unix socket**，`$XDG_RUNTIME_DIR/silkpad.sock`，权限 0600 | 不开网络端口；TS 类型由 `silkpad-proto` 生成（P2） |
| 输出通路 | 主通路 = Hyprland 插件直注（P3，绕过 libinput）；**uinput 为兜底**（P1） | uinput 走 libinput 会被再处理，仅兜底 |
| 滚动语义 | 自研零死区滚动；惯性指数衰减（τ≈400ms，可配） | P1 实测调参 |
| 指针加速 | mac 风格曲线，核心是纯函数 | uinput 模式给虚拟设备配 `accel_profile = flat` 防双重加速；P3 才是最终校准 |
| clickfinger | 1指=左键 / 2指=右键 / 3指=中键 | 抓取后 libinput 不再处理，必须自研（P1） |
| 权限 | udev `uaccess` 只针对 Apple 触控板 VID/PID，**不进 input 组** | 开发机已在 input 组，规则未安装；`dist/70-silkpad.rules` |
| uinput uaccess 行 | **默认注释** | uinput 可伪造任意键入，需评估后打开 |
| 录制样本 | P0 按用户要求延后，P1 实机测试/调参时补 | 见 §7 测试策略 |

---

## 5. 仓库结构

```
silkpad/
├─ crates/
│  ├─ silkpad-core/     # 纯算法（无 IO）：帧/几何、recording 格式、stats、
│  │                    #   scroll/inertia/pointer/tap（P1 新增）、识别器（P4）
│  ├─ silkpad-input/    # evdev 读取、MT 协议 B 状态机、SYN_DROPPED 重同步、设备 profile
│  ├─ silkpad-output/   # uinput 虚拟设备输出（P1 新建）
│  ├─ silkpad-proto/    # API 协议单一来源（生成 JSON Schema + TS 类型）
│  ├─ silkpad-rules/    # 手势→动作规则引擎 + TOML schema（P5）
│  ├─ silkpadd/         # 守护进程
│  └─ silkpadctl/       # CLI：list / watch / record / replay / stats
├─ adapters/hyprland/   # C++ 插件，hyprpm 兼容（P3）
├─ studio/              # Tauri 2 + Svelte 5（独立 Cargo workspace，exclude）
├─ recordings/          # 录制样本；*.jsonl 默认 gitignore，fixtures 需 -f 强制加入
├─ dist/                # udev 规则；后续 systemd unit、PKGBUILD
├─ docs/                # 本文件等文档
└─ .github/workflows/   # CI：backend( fmt/clippy/test ) + studio( check/build )
```

---

## 6. 完整路线图 P0–P6

### P0 ✓ 已完成 — 工作区与数据通路

- Rust workspace、双许可证、README、`.gitignore`、CI（首次 push 已绿）。
- `silkpad-core`：帧/触点类型、单位→mm 换算（MT1 132×112mm 单测锚定）、JSONL 录制格式、统计（报告率/帧间隔/接触面积分布）。
- `silkpad-input`：MT 协议 B 状态机（含 `SYN_DROPPED` 重同步、越界 slot 容错）、设备枚举与 profile、`EVIOCSCLOCKID` 单调时钟、可选 `EVIOCGRAB`。
- `silkpadctl`：`list / watch / record / replay / stats` 全部实机跑通（识别、录制、回放验证过；当时未触碰板子故为 0 帧）。
- `silkpad-proto`（协议骨架）、`silkpadd`（只读骨架）、`silkpad-rules`（占位）。
- studio：Vite+Svelte5+Tauri2 可编译；现有功能——1:1 触控板画布（接触椭圆+轨迹+点击态）、打开/拖入录制文件按原始时间回放（0.1×–2×）、深浅色。
- `adapters/hyprland/README.md` 记录了插件切入点调研（见 P3）。
- **验收**：`cargo test` 14 绿、`clippy -D warnings` 零告警、`svelte-check` 零错误、Tauri 构建通过。

### P1 下一阶段 — 零死区滚动 + 惯性 + 指针 + uinput 兜底

**目标**：两指放下滑动 **≤1mm 即出滚动输出**（libinput 要 1.5mm）；抬手惯性滑行、落指即停；独占设备期间指针/轻点/clickfinger 全部正常；daemon 异常退出后触控板 100% 恢复。

数据通路：

```
event23 ─grab─▶ silkpadd 主循环
                 ├ silkpad-core 新增纯算法（各配单元测试）
                 │   ├ scroll   零死区：第一帧位移即输出；natural_scroll、scroll_factor=0.7
                 │   ├ inertia  抬手取 ~50ms EMA 速度，指数衰减，触点落下立即取消
                 │   ├ pointer  mac 风格加速曲线（纯函数：速度→增益）
                 │   └ tap      轻点状态机（≤150ms 且位移 <1mm → 按落指数发左/右/中键）
                 └ silkpad-output（新 crate）: uinput 虚拟设备
                     REL_X/Y、REL_WHEEL + REL_WHEEL_HI_RES（libinput 平滑转换，无死区）、
                     BTN_LEFT/RIGHT/MIDDLE；设备名 "silkpad virtual pointer"
```

**动作清单（按序）**：

1. 本文档（`docs/Agent.md`）。
2. `silkpad-core`：scroll / inertia / pointer / tap 四模块 + 单测（含零死区断言：第一帧运动必须产生非零滚轮输出；加速曲线单调性断言）。
3. 新建 `silkpad-output` crate：`evdev::uinput::VirtualDeviceBuilder` 封装，逐帧 `SYN_REPORT`，小数滚动量跨帧累积。
4. `silkpadd` 主循环：grab → 读帧 → core 管线 → uinput 输出；TOML 配置 `~/.config/silkpad/config.toml`（自然滚动、scroll_factor、惯性 τ、加速参数、tap 超时、`pointer_accel = "silkpad" | "libinput"`），缺文件用默认值；输出延迟统计（帧时间戳→写入，p50/p99 日志）。
5. `cargo test / clippy -D warnings / fmt` + CI。
6. **实机测试两段协议（每段开始前先声明）**：
   - 短抓取段（~10s，无需操作）：虚拟设备出现、指针移动、点击回路。
   - 配合段：慢速 ≤1mm 两指滑出滚动、甩滑看惯性、落指停、轻点、2 指右键、daemon 退出后一切恢复。
7. 改 Hyprland 配置（**先备份** `general.conf`）：为 `silkpad virtual pointer` 新建 device 块设 `accel_profile = flat`，不动现有 touchpad 块；测完可回滚。
8. 实机测试期间顺手录制样本（慢速小幅两指滑、甩滑、2–5 指轻点/滑动/捏合），存入 `recordings/`，此后作为回归基准。

**风险表**：

| 风险 | 对策 |
|---|---|
| 抓取期间触控板异常 | grab 由 fd 持有，fd 关闭即释放（含 SIGKILL/崩溃）；每段测试前声明 |
| libinput 双重加速 | `accel_profile = flat` + `pointer_accel` 开关两条路都留 |
| 虚拟设备被 libinput 按键仿真干扰 | 只注册需要的按钮，不加 `BTN_TOOL_*` |
| BT 报告率低致惯性不顺 | stats 已统计帧间隔，实测后调 τ |
| 两指滚动中落第三指 | uinput 输出不可撤回 → 立即停滚（回滚/重分类推迟到 P4） |

### P2 — 后端 API 定稿 + studio 实时预览

- `silkpad-proto` 定稿三类方法：**config**（读写/校验/热重载）、**live**（订阅原始触点/识别器状态/触发动作）、**control**（暂停、切设备、录制重放）。
- 由 proto 生成 JSON Schema 和 TypeScript 类型，前后端不漂移。
- `silkpadd` 落地 socket 服务（0600，仅本用户）。
- studio：实时触控画布（接 live 订阅）、参数调节即时生效（滚动速度/惯性/加速）、识别器置信度可视化。
- **验收**：studio 里拖动参数，滚动/指针手感立刻变化。

### P3 — Hyprland 插件（主输出通路，绕过 libinput）

调研已完成（Hyprland 0.56.2 头文件核实，见 `adapters/hyprland/README.md`）：

- `InputManager::onMouseWheel(SAxisEvent)` 注入 `source=finger` 的连续滚动与惯性。
- `onSwipeBegin/Update/End`、`onPinch*`：既驱动 Hyprland 自带手势（`CTrackpadGestures::addGesture`，实现 `ITrackpadGesture` 接口），又经 `PointerGestures` 协议透传给客户端。
- 直接调用这些函数 → 不需要虚拟设备、不被 libinput 二次处理；**mac 风格加速曲线在此最终校准**。
- 上报活跃窗口 class 给后端（P5 分应用规则的数据来源）。
- **验收**：工作区 1:1 跟手滑动；客户端可收 swipe/pinch；滚动无双重加速。

### P4 — 多指手势与防误触

- 三指拖拽：发 BTN_LEFT 按下+持续移动，抬手短暂宽限期可换手续拖。
- 捏合：发原生 pinch；双指双击 = 智能缩放（macOS Look up / Smart Zoom 对应物）。
- 四指/五指捏合：映射概览/桌面（配合 hyprexpo 之类插件或 Quickshell，需调研）。
- 手掌/拇指过滤：touch_major 面积阈值（quirk 已有 PalmSizeThreshold=900 可参考实测值）、悬停抑制、点击瞬间接触面积变化抑制指针抖动。
- 手势重分类与回滚（P1 留下的债：识别错时撤销已发出的滚动，P3 插件通路才可做）。
- **验收**：用录制样本做重放回归 + 实机掌根搁板测试。

### P5 — 规则引擎与 studio 手势库（BTT 对标）

- `silkpad-rules`：TOML 规则 schema（手势 + 应用 + 修饰键 → 动作），动作含命令/按键/Hyprland dispatcher/移动光标。
- 手势全集：1–5 指的轻点/点击/滑动/捏合/旋转、tip-tap（接触面积近似）、角落轻点、边缘滑动。
- studio：手势树左侧列表 + 动作编辑右侧、分应用规则（窗口 class）、曲线编辑器（滚动/惯性/加速）、录制慢放对比识别结果、测试区（显示实际输出事件与延迟）。
- **验收**：录制一段手势 → studio 里回放 → 改规则 → 重放确认判定变化。

### P6 — 打包与 v0.1

- AUR `silkpad-git`、systemd user service、安装 udev uaccess 规则（评估后打开 uinput 行）。
- README 演示 GIF、`silkpadctl stats` 样本报告、GitHub Release v0.1。

---

## 7. 测试策略（横切）

1. **单元测试**：core 纯算法全部离线可测——合成帧序列断言行为（零死区、惯性衰减、加速单调、tap 判定）。
2. **重放回归**：`recordings/` 真实样本离线重放，断言首帧延迟、无跳变、轴行为；P0 延后的录制在 P1 实机测试时补，此后每阶段用到的样本都要归档。
3. **实机协议**：两段抓取测试（见 P1 动作 6），每段前声明、测后验证恢复。
4. **CI**：push/PR 必须绿——backend `fmt + clippy -D warnings + test`，studio `svelte-check + vite build`。

---

## 8. 安全与工作流约定（横切）

- **grab 语义**：独占靠 fd 持有；Ctrl-C / SIGKILL / panic 均由内核释放，不存在卡死的 grab。任何实机独占测试前必须先告知用户。
- **配置修改**：动用户 Hyprland / 系统配置前先备份（`.bak-YYYYMMDD`），并说明可回滚；P1 只加 `device` 块不碰现有 `touchpad` 块。
- **权限**：不把用户加进 `input` 组；发布用 udev `uaccess` 仅授权 Apple 触控板；uinput 行默认注释（能伪造键入，开前评估）。
- **IPC**：socket 位于 `$XDG_RUNTIME_DIR`，0600，仅本用户；不开网络端口。
- **Git**：提交前给用户看改动摘要；推送前单独确认；不提交录制样本（除非 `-f`）、`node_modules`、`target`。
- **配置去重**：用户 hypr 配置里 `hyprland/general.conf` 与 `custom/general.conf` 各有一个 `touchpad {}` 块互相覆盖（`scroll_factor=0.7`、`tap-to-click`、`clickfinger` 分在两处），P1 动配置时顺手统一，先备份。
- **协议演进**：破坏性变更 bump `PROTOCOL_VERSION`（proto crate 顶部常量）。

---

## 9. 当前状态速查

| 项 | 状态 |
|---|---|
| P0 | ✓ 完成，工作区与 evdev 数据通路 |
| P1–P5 | ✓ 核心全栈已落地：`silkpad-core`（零死区滚动/惯性/macOS加速/掌触过滤/三指拖拽/连续1:1多指滑动与捏合/抬手防抖）、`silkpad-rules`（TOML 持久化与分应用规则）、`silkpad-output`（uinput + Hyprland IPC + 插件桥接）、`adapters/hyprland`（原生 Hyprland 0.57.2 插件 `libsilkpad_hyprland.so`）、`silkpad-proto` v1、`silkpadd`、`silkpadctl bridge` |
| Quickshell `ii` 前端 | ✓ `adapters/quickshell-ii/{Silkpad.qml,TrackpadConfig.qml}` 已集成进 `~/.config/quickshell/ii/settings.qml` 并附中英双语翻译 |
| 实机验证 | ✓ Magic Trackpad 1 (`05ac:030e`) 实机接管、原生 Hyprland 插件直连、p50 延迟 ~5µs |
| systemd 单元 | ✓ `dist/silkpad.service` + `dist/install.sh` |
