pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

/**
 * Reactive bridge between Quickshell `ii` and the `silkpadd` daemon.
 *
 * Uses `silkpadctl bridge` over stdin/stdout (newline-delimited JSON-RPC 2.0)
 * and only runs the live stream while at least one consumer holds `acquire()`.
 */
Singleton {
    id: root

    property int consumers: 0
    property bool connected: false
    property bool ready: false
    property string daemonVersion: ""
    property string devicePath: ""
    property string deviceName: ""
    property string deviceModel: "Magic Trackpad"
    property real padWidthMm: 132.0
    property real padHeightMm: 112.0

    property bool enabled: true
    property bool grabbed: false
    property string activeBackend: "none"
    property bool hyprPluginConnected: false
    property string activeApp: ""
    property real activeRateHz: 0.0
    property int latencyP50Us: 0
    property int latencyP99Us: 0

    // Live multitouch + gesture telemetry
    property var contacts: []
    property var trails: ({})
    property bool buttonDown: false
    property string gestureState: "idle"
    property int gestureFingers: 0
    property real gestureProgress: 0.0
    property string gestureDirection: ""
    property real pinchScale: 1.0
    property real velocityMmS: 0.0
    property bool inertiaActive: false
    property bool dragActive: false
    property var recentEvents: []

    // Active configuration object (matches silkpad_core::Config)
    property var config: defaultConfig()
    property int configVersion: 0

    property int _nextReqId: 1
    property var _pendingConfig: null

    signal frameUpdated()
    signal actionTriggered(var event)

    function defaultConfig() {
        return {
            enabled: true,
            grab_device: true,
            output_backend: "auto",
            pointer: {
                enabled: true,
                speed: 0.90,
                accel_profile: "macos",
                accel_strength: 0.90,
                clickfinger: true,
                tap_to_click: true,
                two_finger_tap_right_click: true,
                three_finger_tap_middle_click: true,
                tap_timeout_ms: 170,
                tap_max_move_mm: 1.8,
                click_jitter_guard_ms: 45
            },
            scroll: {
                natural_scroll: true,
                speed: 0.70,
                horizontal_scroll: true,
                inertia_enabled: true,
                inertia_decay_ms: 190.0,
                axis_assist: 0.65,
                two_finger_pinch_zoom: true,
                pinch_sensitivity: 0.85,
                smart_zoom_double_tap: true
            },
            three_finger_drag: {
                enabled: true,
                start_threshold_mm: 1.0,
                drag_lock_ms: 320,
                speed_multiplier: 1.0
            },
            palm: {
                enabled: true,
                palm_major_threshold: 960,
                edge_margin_mm: 7.0,
                lift_guard_ms: 75
            },
            gestures: {
                landing_settle_ms: 28,
                swipe_engage_mm: 2.2,
                swipe_commit_mm: 16.0,
                flick_velocity_mm_s: 155.0,
                flick_min_distance_mm: 5.5,
                direction_lock_ratio: 1.35,
                pinch_commit_delta: 0.20,
                workspace_swipe_scale: 1.0,
                natural_swipe: true,
                hold_duration_ms: 380
            },
            rules: []
        };
    }

    function acquire() {
        consumers += 1;
        if (!bridgeProc.running) {
            bridgeProc.running = true;
        }
    }

    function release() {
        consumers = Math.max(0, consumers - 1);
        if (consumers === 0) {
            bridgeProc.running = false;
            connected = false;
            contacts = [];
            trails = ({});
        }
    }

    function _sendRpc(method, params) {
        if (!bridgeProc.running || !connected)
            return;
        const id = _nextReqId++;
        const payload = params === undefined
            ? { jsonrpc: "2.0", id: id, method: method }
            : { jsonrpc: "2.0", id: id, method: method, params: params };
        bridgeProc.write(JSON.stringify(payload) + "\n");
    }

    function updateConfig(mutator) {
        const next = JSON.parse(JSON.stringify(root.config || defaultConfig()));
        mutator(next);
        root.config = next;
        root.enabled = !!next.enabled;
        root.configVersion += 1;
        root._pendingConfig = next;
        configDebounce.restart();
    }

    function setEnabled(flag) {
        const val = !!flag;
        root.enabled = val;
        if (root.config) {
            const next = JSON.parse(JSON.stringify(root.config));
            next.enabled = val;
            root.config = next;
            root.configVersion += 1;
        }
        _sendRpc("set_enabled", { enabled: val });
    }

    function resetConfig() {
        _sendRpc("reset_config");
    }

    function refreshStatus() {
        _sendRpc("get_status");
        _sendRpc("get_config");
    }

    function startDaemon() {
        Quickshell.execDetached(["bash", "-c",
            "systemctl --user start silkpad.service 2>/dev/null || (command -v silkpadd >/dev/null && nohup silkpadd >/tmp/silkpadd.log 2>&1 &)"
        ]);
    }

    function restartDaemon() {
        Quickshell.execDetached(["bash", "-c",
            "systemctl --user restart silkpad.service 2>/dev/null || (pkill -x silkpadd 2>/dev/null; sleep 0.2; nohup silkpadd >/tmp/silkpadd.log 2>&1 &)"
        ]);
    }

    function loadHyprPlugin() {
        Quickshell.execDetached(["bash", "-c",
            "for p in \"$HOME/.local/lib/silkpad/libsilkpad_hyprland.so\" \"$HOME/Documents/workspace/silkpad/adapters/hyprland/libsilkpad_hyprland.so\"; do " +
            "if [ -f \"$p\" ]; then hyprctl plugin load \"$p\"; break; fi; done"
        ]);
    }

    function _applyGeometry(geo) {
        if (!geo || !geo.x || !geo.y)
            return;
        const xSpan = geo.x.max - geo.x.min;
        const ySpan = geo.y.max - geo.y.min;
        const xRes = geo.x.resolution > 0 ? geo.x.resolution : (xSpan / (geo.size_hint_mm ? geo.size_hint_mm[0] : 132));
        const yRes = geo.y.resolution > 0 ? geo.y.resolution : (ySpan / (geo.size_hint_mm ? geo.size_hint_mm[1] : 112));
        if (xRes > 0 && yRes > 0) {
            root.padWidthMm = Math.max(40, xSpan / xRes);
            root.padHeightMm = Math.max(40, ySpan / yRes);
        }
    }

    function _applyStatus(s) {
        if (!s)
            return;
        root.daemonVersion = s.daemon_version || "";
        root.devicePath = s.device_path || "";
        if (s.device) {
            root.deviceName = s.device.name || "";
            root.deviceModel = s.device.model || s.device.name || "Touchpad";
        } else {
            root.deviceName = "";
            root.deviceModel = "";
        }
        _applyGeometry(s.geometry);
        root.enabled = !!s.enabled;
        root.grabbed = !!s.grabbed;
        root.activeBackend = s.active_backend || "none";
        root.hyprPluginConnected = !!s.hypr_plugin_connected;
        root.activeApp = s.active_app || "";
        root.activeRateHz = s.active_rate_hz || 0;
        root.latencyP50Us = s.latency_p50_us || 0;
        root.latencyP99Us = s.latency_p99_us || 0;
        if (s.gesture)
            _applyGesture(s.gesture);
        if (Array.isArray(s.recent_events))
            root.recentEvents = s.recent_events;
    }

    function _applyGesture(g) {
        if (!g)
            return;
        root.gestureState = g.state || "idle";
        root.gestureFingers = g.fingers || 0;
        root.gestureProgress = g.progress || 0;
        root.gestureDirection = g.direction || "";
        root.pinchScale = g.pinch_scale || 1.0;
        root.velocityMmS = g.velocity_mm_s || 0;
        root.inertiaActive = !!g.inertia_active;
        root.dragActive = !!g.drag_active;
        root.buttonDown = !!g.button_down;
    }

    function _updateTrails(frameContacts) {
        const next = {};
        if (Array.isArray(frameContacts)) {
            for (let i = 0; i < frameContacts.length; ++i) {
                const c = frameContacts[i];
                const key = String(c.id);
                const prev = root.trails[key] ? root.trails[key].slice(-16) : [];
                prev.push({ x: c.x, y: c.y });
                next[key] = prev;
            }
        }
        root.trails = next;
    }

    function _handleMessage(raw) {
        let msg;
        try {
            msg = JSON.parse(raw);
        } catch (e) {
            return;
        }

        // Notifications
        if (msg.method) {
            switch (msg.method) {
            case "bridge_state":
                root.connected = !!(msg.params && msg.params.connected);
                if (!root.connected) {
                    root.contacts = [];
                    root.trails = ({});
                    root.gestureState = "idle";
                    root.gestureFingers = 0;
                }
                break;
            case "live":
                if (msg.params) {
                    const p = msg.params;
                    if (p.frame) {
                        root.contacts = p.frame.contacts || [];
                        _updateTrails(root.contacts);
                    }
                    _applyGesture(p.gesture);
                    root.activeApp = p.active_app || "";
                    root.activeBackend = p.active_backend || root.activeBackend;
                    root.hyprPluginConnected = !!p.hypr_plugin_connected;
                    root.grabbed = !!p.grabbed;
                    root.enabled = !!p.enabled;
                    root.activeRateHz = p.active_rate_hz || 0;
                    root.latencyP50Us = p.latency_p50_us || 0;
                    root.frameUpdated();
                }
                break;
            case "action_event":
                if (msg.params) {
                    const list = [msg.params].concat(root.recentEvents || []).slice(0, 20);
                    root.recentEvents = list;
                    root.actionTriggered(msg.params);
                }
                break;
            case "config_changed":
                if (msg.params) {
                    root.config = msg.params;
                    root.enabled = !!msg.params.enabled;
                    root.ready = true;
                    root.configVersion += 1;
                }
                break;
            case "status_changed":
                _applyStatus(msg.params);
                break;
            }
            return;
        }

        // RPC Responses
        if (msg.result !== undefined && msg.result !== null) {
            if (msg.id === 100001 || msg.result.daemon_version !== undefined) {
                _applyStatus(msg.result);
            } else if (msg.id === 100002 || (msg.result.pointer !== undefined && msg.result.scroll !== undefined)) {
                root.config = msg.result;
                root.enabled = !!msg.result.enabled;
                root.ready = true;
                root.configVersion += 1;
            }
        }
    }

    Timer {
        id: configDebounce
        interval: 45
        repeat: false
        onTriggered: {
            if (root._pendingConfig) {
                root._sendRpc("set_config", root._pendingConfig);
                root._pendingConfig = null;
            }
        }
    }

    Process {
        id: bridgeProc
        running: false
        stdinEnabled: true
        command: [
            "bash", "-c",
            "BIN=$(command -v silkpadctl || echo \"$HOME/Documents/workspace/silkpad/target/release/silkpadctl\"); exec \"$BIN\" bridge --fps 45"
        ]
        stdout: SplitParser {
            onRead: line => {
                if (line && line.length > 0)
                    root._handleMessage(line);
            }
        }
        onExited: {
            root.connected = false;
            if (root.consumers > 0)
                restartTimer.restart();
        }
    }

    Timer {
        id: restartTimer
        interval: 1500
        repeat: false
        onTriggered: {
            if (root.consumers > 0 && !bridgeProc.running)
                bridgeProc.running = true;
        }
    }
}
