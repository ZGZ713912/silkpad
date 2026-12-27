import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Quickshell
import qs.services
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.common.functions

ContentPage {
    id: root
    forceWidth: true
    baseWidth: 680

    property int currentTab: 0
    property int fingerFilter: 0 // 0 = All, 2/3/4/5 = specific finger count
    property string expandedRuleId: ""
    property string lastTriggeredBanner: ""

    Component.onCompleted: {
        Silkpad.acquire();
    }
    Component.onDestruction: {
        Silkpad.release();
    }

    Connections {
        target: Silkpad
        function onFrameUpdated() {
            padCanvas.requestPaint();
        }
        function onActionTriggered(ev) {
            root.lastTriggeredBanner = `${ev.rule_name} · ${ev.action_label}`;
            bannerTimer.restart();
        }
    }

    Timer {
        id: bannerTimer
        interval: 2200
        repeat: false
        onTriggered: root.lastTriggeredBanner = ""
    }

    // --- Preset catalog for macOS-like one-click gesture binding ---
    readonly property var actionPresets: [
        { id: "workspace_1to1", label: Translation.tr("1:1 Workspace Swipe"), icon: "view_carousel",
          action: { type: "workspace_swipe1_to1" } },
        { id: "ii_overview", label: Translation.tr("Mission Control / Overview"), icon: "grid_view",
          action: { type: "quickshell_ipc", target: "search", function: "workspacesToggle", args: [] } },
        { id: "ii_search", label: Translation.tr("App Launcher (Launchpad)"), icon: "apps",
          action: { type: "quickshell_ipc", target: "search", function: "toggle", args: [] } },
        { id: "ii_bar", label: Translation.tr("Toggle Top Bar"), icon: "toast",
          action: { type: "quickshell_ipc", target: "bar", function: "toggle", args: [] } },
        { id: "ii_sidebar_right", label: Translation.tr("Control Center (Right Sidebar)"), icon: "tune",
          action: { type: "quickshell_ipc", target: "sidebarRight", function: "toggle", args: [] } },
        { id: "ii_sidebar_left", label: Translation.tr("Left Sidebar / AI"), icon: "dock_to_right",
          action: { type: "quickshell_ipc", target: "sidebarLeft", function: "toggle", args: [] } },
        { id: "ii_session", label: Translation.tr("Session Power Menu"), icon: "power_settings_new",
          action: { type: "quickshell_ipc", target: "session", function: "toggle", args: [] } },
        { id: "ii_media", label: Translation.tr("Media Controls"), icon: "music_note",
          action: { type: "quickshell_ipc", target: "mediaControls", function: "toggle", args: [] } },
        { id: "hypr_ws_next", label: Translation.tr("Next Workspace"), icon: "arrow_forward",
          action: { type: "hyprland_dispatch", dispatcher: "workspace", args: "r+1" } },
        { id: "hypr_ws_prev", label: Translation.tr("Previous Workspace"), icon: "arrow_back",
          action: { type: "hyprland_dispatch", dispatcher: "workspace", args: "r-1" } },
        { id: "hypr_fullscreen", label: Translation.tr("Toggle Fullscreen"), icon: "fullscreen",
          action: { type: "hyprland_dispatch", dispatcher: "fullscreen", args: "1" } },
        { id: "hypr_float", label: Translation.tr("Toggle Floating Window"), icon: "picture_in_picture_alt",
          action: { type: "hyprland_dispatch", dispatcher: "togglefloating", args: "" } },
        { id: "hypr_kill", label: Translation.tr("Close Active Window"), icon: "close",
          action: { type: "hyprland_dispatch", dispatcher: "killactive", args: "" } },
        { id: "hypr_focus_u", label: Translation.tr("Focus Window Up"), icon: "keyboard_arrow_up",
          action: { type: "hyprland_dispatch", dispatcher: "movefocus", args: "u" } },
        { id: "hypr_focus_d", label: Translation.tr("Focus Window Down"), icon: "keyboard_arrow_down",
          action: { type: "hyprland_dispatch", dispatcher: "movefocus", args: "d" } },
        { id: "hypr_focus_l", label: Translation.tr("Focus Window Left"), icon: "keyboard_arrow_left",
          action: { type: "hyprland_dispatch", dispatcher: "movefocus", args: "l" } },
        { id: "hypr_focus_r", label: Translation.tr("Focus Window Right"), icon: "keyboard_arrow_right",
          action: { type: "hyprland_dispatch", dispatcher: "movefocus", args: "r" } },
        { id: "key_back", label: Translation.tr("Navigate Back (Alt+Left)"), icon: "undo",
          action: { type: "key_combo", keys: ["LEFTALT", "LEFT"] } },
        { id: "key_forward", label: Translation.tr("Navigate Forward (Alt+Right)"), icon: "redo",
          action: { type: "key_combo", keys: ["LEFTALT", "RIGHT"] } },
        { id: "key_next_tab", label: Translation.tr("Next Tab (Ctrl+Tab)"), icon: "tab",
          action: { type: "key_combo", keys: ["LEFTCTRL", "TAB"] } },
        { id: "key_prev_tab", label: Translation.tr("Previous Tab (Ctrl+Shift+Tab)"), icon: "tab_unselected",
          action: { type: "key_combo", keys: ["LEFTCTRL", "LEFTSHIFT", "TAB"] } },
        { id: "cont_volume", label: Translation.tr("Continuous Volume Scrub"), icon: "volume_up",
          action: { type: "continuous_volume" } },
        { id: "cont_brightness", label: Translation.tr("Continuous Brightness Scrub"), icon: "brightness_6",
          action: { type: "continuous_brightness" } },
        { id: "smart_zoom", label: Translation.tr("Smart Zoom"), icon: "zoom_in",
          action: { type: "smart_zoom" } },
        { id: "custom_hypr", label: Translation.tr("Custom Hyprland Dispatcher..."), icon: "terminal",
          action: { type: "hyprland_dispatch", dispatcher: "exec", args: "" } },
        { id: "custom_keys", label: Translation.tr("Custom Key Combo..."), icon: "keyboard",
          action: { type: "key_combo", keys: ["LEFTCTRL", "T"] } },
        { id: "custom_cmd", label: Translation.tr("Custom Shell Command..."), icon: "code",
          action: { type: "command", command: "" } },
        { id: "disabled", label: Translation.tr("Disabled"), icon: "block",
          action: { type: "disabled" } }
    ]

    function presetIndexForAction(action) {
        if (!action || !action.type)
            return actionPresets.length - 1;
        for (let i = 0; i < actionPresets.length; ++i) {
            const p = actionPresets[i].action;
            if (p.type !== action.type)
                continue;
            if (p.type === "workspace_swipe1_to1" || p.type === "continuous_volume"
                    || p.type === "continuous_brightness" || p.type === "smart_zoom"
                    || p.type === "disabled") {
                return i;
            }
            if (p.type === "quickshell_ipc" && p.target === action.target && p.function === action.function)
                return i;
            if (p.type === "hyprland_dispatch" && p.dispatcher === action.dispatcher && (p.args || "") === (action.args || ""))
                return i;
            if (p.type === "key_combo" && JSON.stringify(p.keys) === JSON.stringify(action.keys))
                return i;
        }
        if (action.type === "hyprland_dispatch")
            return actionPresets.findIndex(x => x.id === "custom_hypr");
        if (action.type === "key_combo")
            return actionPresets.findIndex(x => x.id === "custom_keys");
        if (action.type === "command")
            return actionPresets.findIndex(x => x.id === "custom_cmd");
        return actionPresets.length - 1;
    }

    function gestureIcon(g) {
        if (!g) return "touch_app";
        if (g.kind === "pinch")
            return g.direction === "in" ? "close_fullscreen" : "open_in_full";
        if (g.kind === "tap" || g.kind === "double_tap")
            return "touch_app";
        if (g.kind === "click")
            return "ads_click";
        if (g.kind === "hold")
            return "pan_tool";
        switch (g.direction) {
        case "left": return "swipe_left";
        case "right": return "swipe_right";
        case "up": return "swipe_up";
        case "down": return "swipe_down";
        case "horizontal": return "swap_horiz";
        case "vertical": return "swap_vert";
        default: return "swipe";
        }
    }

    function gestureLabel(g) {
        if (!g) return "";
        const f = g.fingers || 0;
        const fLabel = Translation.tr("%1F").arg(f);
        if (g.kind === "swipe") {
            const dirMap = {
                "left": Translation.tr("Swipe Left"),
                "right": Translation.tr("Swipe Right"),
                "up": Translation.tr("Swipe Up"),
                "down": Translation.tr("Swipe Down"),
                "horizontal": Translation.tr("Horizontal Swipe"),
                "vertical": Translation.tr("Vertical Swipe")
            };
            return `${fLabel} · ${dirMap[g.direction] || g.direction}`;
        }
        if (g.kind === "pinch") {
            return `${fLabel} · ${g.direction === "in" ? Translation.tr("Pinch In") : Translation.tr("Spread Out")}`;
        }
        if (g.kind === "tap")
            return `${fLabel} · ${Translation.tr("Tap")}`;
        if (g.kind === "click")
            return `${fLabel} · ${Translation.tr("Click")}`;
        if (g.kind === "double_tap")
            return `${fLabel} · ${Translation.tr("Double Tap")}`;
        if (g.kind === "hold")
            return `${fLabel} · ${Translation.tr("Hold")}`;
        return fLabel;
    }

    function gestureStateDisplay() {
        switch (Silkpad.gestureState) {
        case "pointing": return Translation.tr("Pointing");
        case "scrolling": return Translation.tr("2F Smooth Scroll");
        case "inertia": return Translation.tr("Inertia Coast · %1 mm/s").arg(Math.round(Silkpad.velocityMmS));
        case "pinch": return Translation.tr("2F Pinch · %1×").arg(Silkpad.pinchScale.toFixed(2));
        case "three_finger_drag": return Translation.tr("3F Dragging");
        case "drag_lock": return Translation.tr("3F Drag Lock (Reposition)");
        case "swiping": return Translation.tr("%1F Swipe %2 · %3%")
            .arg(Silkpad.gestureFingers)
            .arg(Silkpad.gestureDirection)
            .arg(Math.round(Silkpad.gestureProgress * 100));
        case "pinching": return Translation.tr("%1F Pinch · %2×")
            .arg(Silkpad.gestureFingers)
            .arg(Silkpad.pinchScale.toFixed(2));
        case "lift_guard": return Translation.tr("Anti-Bounce Guard");
        default: return Translation.tr("Ready — touch Magic Trackpad to preview");
        }
    }

    function filteredRules() {
        const all = (Silkpad.config && Array.isArray(Silkpad.config.rules)) ? Silkpad.config.rules : [];
        if (root.fingerFilter === 0)
            return all;
        return all.filter(r => r && r.gesture && r.gesture.fingers === root.fingerFilter);
    }

    function addNewRule() {
        const fingers = root.fingerFilter > 0 ? root.fingerFilter : 4;
        const newId = "custom_" + Date.now();
        Silkpad.updateConfig(c => {
            if (!Array.isArray(c.rules))
                c.rules = [];
            c.rules.push({
                id: newId,
                enabled: true,
                name: Translation.tr("New Gesture"),
                gesture: { kind: "swipe", fingers: fingers, direction: "up" },
                action: { type: "quickshell_ipc", target: "search", function: "workspacesToggle", args: [] }
            });
        });
        root.expandedRuleId = newId;
    }

    // Reusable clean slider row using `onMoved` (avoids reactive feedback loops)
    component TrackpadSliderRow: RowLayout {
        id: sRow
        property string icon: ""
        property string label: ""
        property string tooltipText: ""
        property string valueText: ""
        property real modelValue: 0
        property real from: 0
        property real to: 1
        property real stepSize: 0.05
        signal userMoved(real newValue)

        Layout.fillWidth: true
        Layout.leftMargin: 6
        Layout.rightMargin: 6
        spacing: 10

        RowLayout {
            spacing: 8
            Layout.preferredWidth: 185
            OptionalMaterialSymbol {
                icon: sRow.icon
                iconSize: Appearance.font.pixelSize.larger
                opacity: sRow.enabled ? 1 : 0.4
            }
            StyledText {
                Layout.fillWidth: true
                text: sRow.label
                elide: Text.ElideRight
                color: Appearance.colors.colOnSecondaryContainer
                opacity: sRow.enabled ? 1 : 0.4
            }
            StyledToolTip {
                visible: sRow.tooltipText.length > 0 && parent.hovered
                text: sRow.tooltipText
            }
        }

        StyledSlider {
            id: innerSlider
            Layout.fillWidth: true
            configuration: StyledSlider.Configuration.XS
            from: sRow.from
            to: sRow.to
            stepSize: sRow.stepSize
            usePercentTooltip: false
            tooltipContent: sRow.valueText
            value: sRow.modelValue
            onMoved: sRow.userMoved(value)
        }

        Rectangle {
            Layout.preferredWidth: 74
            implicitHeight: 26
            radius: Appearance.rounding.full
            color: Appearance.colors.colSecondaryContainer
            StyledText {
                anchors.centerIn: parent
                text: sRow.valueText
                font.pixelSize: Appearance.font.pixelSize.smaller
                font.family: Appearance.font.family.numbers
                color: Appearance.colors.colOnSecondaryContainer
            }
        }
    }

    // =========================================================================
    // 1. HERO CARD: Live Magic Trackpad Visualizer + Status Controls
    // =========================================================================
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: heroRow.implicitHeight + 28
        radius: Appearance.rounding.large
        color: Appearance.m3colors.m3surfaceContainer
        border.width: 1
        border.color: Appearance.colors.colOutlineVariant

        RowLayout {
            id: heroRow
            anchors.fill: parent
            anchors.margins: 14
            spacing: 18

            // Interactive 1:1 Magic Trackpad preview surface
            Item {
                Layout.preferredWidth: 238
                Layout.preferredHeight: 202
                Layout.alignment: Qt.AlignVCenter

                Rectangle {
                    id: padShell
                    anchors.fill: parent
                    radius: 16
                    color: Appearance.m3colors.m3surfaceContainerHighest
                    border.width: Silkpad.buttonDown ? 2 : 1.5
                    border.color: Silkpad.buttonDown
                        ? Appearance.colors.colPrimary
                        : Appearance.colors.colOutlineVariant
                    scale: Silkpad.buttonDown ? 0.985 : 1.0

                    Behavior on scale {
                        NumberAnimation { duration: 70; easing.type: Easing.OutCubic }
                    }
                    Behavior on border.color {
                        ColorAnimation { duration: 100 }
                    }

                    Canvas {
                        id: padCanvas
                        anchors.fill: parent
                        anchors.margins: 6

                        onPaint: {
                            const ctx = getContext("2d");
                            ctx.clearRect(0, 0, width, height);

                            const wMm = Math.max(40, Silkpad.padWidthMm);
                            const hMm = Math.max(40, Silkpad.padHeightMm);
                            const sx = width / wMm;
                            const sy = height / hMm;

                            // Subtle tactile dot grid
                            ctx.fillStyle = Qt.rgba(0.55, 0.55, 0.62, 0.16);
                            for (let gx = 16; gx < width - 10; gx += 22) {
                                for (let gy = 16; gy < height - 10; gy += 22) {
                                    ctx.beginPath();
                                    ctx.arc(gx, gy, 1.0, 0, Math.PI * 2);
                                    ctx.fill();
                                }
                            }

                            const palette = ["#0a84ff", "#30d158", "#ff9f0a", "#ff375f", "#bf5af2", "#64d2ff"];

                            // Motion trails
                            const trails = Silkpad.trails || {};
                            for (const idKey in trails) {
                                const pts = trails[idKey];
                                if (!pts || pts.length < 2)
                                    continue;
                                for (let i = 1; i < pts.length; ++i) {
                                    const alpha = (i / pts.length) * 0.45;
                                    ctx.strokeStyle = Qt.rgba(0.45, 0.68, 1.0, alpha);
                                    ctx.lineWidth = 2.0 * (i / pts.length);
                                    ctx.lineCap = "round";
                                    ctx.beginPath();
                                    ctx.moveTo(pts[i - 1].x * sx, pts[i - 1].y * sy);
                                    ctx.lineTo(pts[i].x * sx, pts[i].y * sy);
                                    ctx.stroke();
                                }
                            }

                            // Active finger contact ellipses
                            const contacts = Silkpad.contacts || [];
                            const ELLIPSE_MM_PER_UNIT = 0.04;
                            for (let i = 0; i < contacts.length; ++i) {
                                const c = contacts[i];
                                const cx = c.x * sx;
                                const cy = c.y * sy;
                                const rx = Math.min(13.0, Math.max((c.major * ELLIPSE_MM_PER_UNIT) / 2, 4.2)) * sx;
                                const ry = Math.min(10.0, Math.max((c.minor * ELLIPSE_MM_PER_UNIT) / 2, 4.2)) * sy;
                                const angle = ((c.orientation || 0) / 32.0) * (Math.PI / 2.0);
                                const col = palette[(c.slot || i) % palette.length];

                                ctx.save();
                                ctx.translate(cx, cy);
                                ctx.rotate(angle);

                                // Soft glow halo
                                ctx.beginPath();
                                ctx.ellipse(-rx * 1.35, -ry * 1.35, rx * 2.7, ry * 2.7);
                                ctx.fillStyle = col;
                                ctx.globalAlpha = 0.18;
                                ctx.fill();

                                // Core fingertip
                                ctx.beginPath();
                                ctx.ellipse(-rx, -ry, rx * 2, ry * 2);
                                ctx.fillStyle = col;
                                ctx.globalAlpha = 0.85;
                                ctx.fill();

                                ctx.lineWidth = 1.4;
                                ctx.strokeStyle = "#ffffff";
                                ctx.globalAlpha = 0.7;
                                ctx.stroke();
                                ctx.restore();
                            }

                            // Gesture progress bar along bottom edge of pad
                            if (Silkpad.gestureProgress > 0.02) {
                                const barW = (width - 20) * Math.min(1.0, Silkpad.gestureProgress);
                                ctx.fillStyle = Appearance.colors.colPrimary;
                                ctx.globalAlpha = 0.85;
                                ctx.fillRect(10, height - 6, barW, 3);
                            }
                        }
                    }

                    // Bottom live state pill inside trackpad preview
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 10
                        radius: Appearance.rounding.full
                        color: root.lastTriggeredBanner.length > 0
                            ? Appearance.colors.colPrimary
                            : ColorUtils.transparentize(Appearance.m3colors.m3surface, 0.15)
                        implicitHeight: 24
                        implicitWidth: Math.min(parent.width - 16, padBadgeText.implicitWidth + 18)

                        StyledText {
                            id: padBadgeText
                            anchors.centerIn: parent
                            width: Math.min(implicitWidth, parent.width - 12)
                            elide: Text.ElideRight
                            horizontalAlignment: Text.AlignHCenter
                            font.pixelSize: Appearance.font.pixelSize.smaller
                            font.weight: Font.Medium
                            color: root.lastTriggeredBanner.length > 0
                                ? Appearance.colors.colOnPrimary
                                : Appearance.colors.colOnSurface
                            text: root.lastTriggeredBanner.length > 0
                                ? `✓ ${root.lastTriggeredBanner}`
                                : root.gestureStateDisplay()
                        }
                    }
                }
            }

            // Right status & quick control column
            ColumnLayout {
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignVCenter
                spacing: 10

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    MaterialSymbol {
                        text: "touch_app"
                        iconSize: 26
                        color: Silkpad.connected ? Appearance.colors.colPrimary : Appearance.colors.colSubtext
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        StyledText {
                            text: Silkpad.connected
                                ? (Silkpad.deviceModel || Translation.tr("No Trackpad Connected"))
                                : Translation.tr("Silkpad Daemon Offline")
                            font.pixelSize: Appearance.font.pixelSize.larger
                            font.weight: Font.DemiBold
                            color: Appearance.colors.colOnSurface
                        }
                        StyledText {
                            font.pixelSize: Appearance.font.pixelSize.smaller
                            color: Appearance.colors.colSubtext
                            text: Silkpad.connected
                                ? `${Math.round(Silkpad.padWidthMm)}×${Math.round(Silkpad.padHeightMm)} mm · ${Silkpad.devicePath || "-"}`
                                : Translation.tr("Start silkpadd to enable macOS-grade zero-deadzone gestures")
                        }
                    }
                }

                // Telemetry & backend badges
                Flow {
                    Layout.fillWidth: true
                    spacing: 6

                    Rectangle {
                        radius: Appearance.rounding.full
                        implicitHeight: 24
                        implicitWidth: backendRow.implicitWidth + 16
                        color: Silkpad.hyprPluginConnected
                            ? Appearance.colors.colPrimaryContainer
                            : Appearance.colors.colSecondaryContainer
                        RowLayout {
                            id: backendRow
                            anchors.centerIn: parent
                            spacing: 4
                            MaterialSymbol {
                                text: Silkpad.hyprPluginConnected ? "bolt" : "usb"
                                iconSize: 15
                                color: Silkpad.hyprPluginConnected
                                    ? Appearance.colors.colOnPrimaryContainer
                                    : Appearance.colors.colOnSecondaryContainer
                            }
                            StyledText {
                                font.pixelSize: Appearance.font.pixelSize.smaller
                                font.weight: Font.Medium
                                color: Silkpad.hyprPluginConnected
                                    ? Appearance.colors.colOnPrimaryContainer
                                    : Appearance.colors.colOnSecondaryContainer
                                text: Silkpad.hyprPluginConnected
                                    ? Translation.tr("Hyprland 1:1 Native")
                                    : (Silkpad.activeBackend === "uinput"
                                        ? Translation.tr("uinput Backend")
                                        : Translation.tr("Disconnected"))
                            }
                        }
                    }

                    Rectangle {
                        visible: Silkpad.connected
                        radius: Appearance.rounding.full
                        implicitHeight: 24
                        implicitWidth: grabLabel.implicitWidth + 14
                        color: Silkpad.grabbed
                            ? Appearance.colors.colSecondaryContainer
                            : Appearance.m3colors.m3surfaceContainerHigh
                        StyledText {
                            id: grabLabel
                            anchors.centerIn: parent
                            font.pixelSize: Appearance.font.pixelSize.smaller
                            color: Appearance.colors.colOnSecondaryContainer
                            text: Silkpad.grabbed ? Translation.tr("Exclusive Grab") : Translation.tr("Observe Only")
                        }
                    }

                    Rectangle {
                        visible: Silkpad.connected && Silkpad.activeRateHz > 1
                        radius: Appearance.rounding.full
                        implicitHeight: 24
                        implicitWidth: rateLabel.implicitWidth + 14
                        color: Appearance.m3colors.m3surfaceContainerHigh
                        StyledText {
                            id: rateLabel
                            anchors.centerIn: parent
                            font.pixelSize: Appearance.font.pixelSize.smaller
                            font.family: Appearance.font.family.numbers
                            color: Appearance.colors.colOnSurfaceVariant
                            text: `${Math.round(Silkpad.activeRateHz)} Hz · ${Silkpad.latencyP50Us} µs`
                        }
                    }
                }

                // Master toggle
                ConfigSwitch {
                    buttonIcon: "power_settings_new"
                    text: Translation.tr("Enable Silkpad Trackpad Engine")
                    enabled: Silkpad.connected
                    checked: Silkpad.enabled
                    onCheckedChanged: {
                        if (Silkpad.ready && checked !== Silkpad.enabled)
                            Silkpad.setEnabled(checked);
                    }
                    StyledToolTip {
                        text: Translation.tr("Turn off to immediately release the trackpad back to libinput")
                    }
                }

                // Quick action row
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6

                    RippleButtonWithIcon {
                        visible: !Silkpad.connected
                        Layout.fillWidth: true
                        materialIcon: "play_arrow"
                        mainText: Translation.tr("Start Daemon")
                        onClicked: Silkpad.startDaemon()
                    }

                    RippleButtonWithIcon {
                        visible: Silkpad.connected && !Silkpad.hyprPluginConnected
                        Layout.fillWidth: true
                        materialIcon: "extension"
                        mainText: Translation.tr("Load Hyprland 1:1 Plugin")
                        onClicked: Silkpad.loadHyprPlugin()
                        StyledToolTip {
                            text: Translation.tr("Loads libsilkpad_hyprland.so for true 1:1 follow-finger workspace swipe and native Wayland pinch")
                        }
                    }

                    RippleButtonWithIcon {
                        visible: Silkpad.connected
                        Layout.fillWidth: true
                        materialIcon: "restart_alt"
                        mainText: Translation.tr("macOS Defaults")
                        onClicked: Silkpad.resetConfig()
                        StyledToolTip {
                            text: Translation.tr("Restore curated macOS-grade scroll, 3-finger drag, and gesture presets")
                        }
                    }
                }
            }
        }
    }

    // =========================================================================
    // 2. MACOS-STYLE SUB-TABS
    // =========================================================================
    SecondaryTabBar {
        id: tabBar
        currentIndex: root.currentTab
        onCurrentIndexChanged: root.currentTab = currentIndex

        SecondaryTabButton {
            buttonIcon: "ads_click"
            buttonText: Translation.tr("Point & Click")
        }
        SecondaryTabButton {
            buttonIcon: "swap_vert"
            buttonText: Translation.tr("Scroll & Zoom")
        }
        SecondaryTabButton {
            buttonIcon: "swipe"
            buttonText: Translation.tr("More Gestures")
        }
        SecondaryTabButton {
            buttonIcon: "tune"
            buttonText: Translation.tr("Feel & Tuning")
        }
    }

    // =========================================================================
    // TAB 0: POINT & CLICK
    // =========================================================================
    ColumnLayout {
        visible: root.currentTab === 0
        Layout.fillWidth: true
        spacing: 22

        ContentSection {
            icon: "mouse"
            title: Translation.tr("Tracking & Acceleration")

            TrackpadSliderRow {
                icon: "speed"
                label: Translation.tr("Tracking speed")
                from: 0.25
                to: 2.50
                stepSize: 0.05
                modelValue: Silkpad.config.pointer.speed
                valueText: `${Silkpad.config.pointer.speed.toFixed(2)}×`
                onUserMoved: v => Silkpad.updateConfig(c => { c.pointer.speed = Math.round(v * 100) / 100; })
            }

            ContentSubsection {
                title: Translation.tr("Acceleration curve")
                tooltip: Translation.tr("macOS S-Curve keeps slow movements pixel-accurate while boosting quick flicks across wide monitors")
                ConfigSelectionArray {
                    currentValue: Silkpad.config.pointer.accel_profile
                    onSelected: v => Silkpad.updateConfig(c => { c.pointer.accel_profile = v; })
                    options: [
                        { displayName: Translation.tr("macOS S-Curve"), icon: "show_chart", value: "macos" },
                        { displayName: Translation.tr("Adaptive"), icon: "trending_up", value: "adaptive" },
                        { displayName: Translation.tr("Flat (1:1)"), icon: "horizontal_rule", value: "flat" }
                    ]
                }
            }

            TrackpadSliderRow {
                enabled: Silkpad.config.pointer.accel_profile !== "flat"
                icon: "bolt"
                label: Translation.tr("Acceleration strength")
                from: 0.0
                to: 2.0
                stepSize: 0.05
                modelValue: Silkpad.config.pointer.accel_strength
                valueText: `${Math.round(Silkpad.config.pointer.accel_strength * 100)}%`
                onUserMoved: v => Silkpad.updateConfig(c => { c.pointer.accel_strength = Math.round(v * 100) / 100; })
            }
        }

        ContentSection {
            icon: "touch_app"
            title: Translation.tr("Tap & Click")

            ConfigSwitch {
                buttonIcon: "touch_app"
                text: Translation.tr("Tap to click")
                checked: Silkpad.config.pointer.tap_to_click
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.pointer.tap_to_click)
                        Silkpad.updateConfig(c => { c.pointer.tap_to_click = checked; });
                }
            }

            ConfigRow {
                uniform: true
                ConfigSwitch {
                    enabled: Silkpad.config.pointer.tap_to_click
                    buttonIcon: "right_click"
                    text: Translation.tr("Two-finger tap = Right click")
                    checked: Silkpad.config.pointer.two_finger_tap_right_click
                    onCheckedChanged: {
                        if (Silkpad.ready && checked !== Silkpad.config.pointer.two_finger_tap_right_click)
                            Silkpad.updateConfig(c => { c.pointer.two_finger_tap_right_click = checked; });
                    }
                }
                ConfigSwitch {
                    enabled: Silkpad.config.pointer.tap_to_click
                    buttonIcon: "mouse"
                    text: Translation.tr("Three-finger tap = Middle click")
                    checked: Silkpad.config.pointer.three_finger_tap_middle_click
                    onCheckedChanged: {
                        if (Silkpad.ready && checked !== Silkpad.config.pointer.three_finger_tap_middle_click)
                            Silkpad.updateConfig(c => { c.pointer.three_finger_tap_middle_click = checked; });
                    }
                }
            }

            ConfigSwitch {
                buttonIcon: "fingerprint"
                text: Translation.tr("Clickfinger (Physical 1F Left / 2F Right / 3F Middle)")
                checked: Silkpad.config.pointer.clickfinger
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.pointer.clickfinger)
                        Silkpad.updateConfig(c => { c.pointer.clickfinger = checked; });
                }
            }
        }

        ContentSection {
            icon: "drag_pan"
            title: Translation.tr("Three-Finger Drag (macOS Style)")

            ConfigSwitch {
                buttonIcon: "drag_indicator"
                text: Translation.tr("Enable three-finger drag")
                checked: Silkpad.config.three_finger_drag.enabled
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.three_finger_drag.enabled)
                        Silkpad.updateConfig(c => { c.three_finger_drag.enabled = checked; });
                }
                StyledToolTip {
                    text: Translation.tr("Drag windows and select text with three fingers at <1ms latency. Turn off to use 3-finger swipe rules instead.")
                }
            }

            TrackpadSliderRow {
                enabled: Silkpad.config.three_finger_drag.enabled
                icon: "straighten"
                label: Translation.tr("Engage distance")
                from: 0.4
                to: 3.0
                stepSize: 0.1
                modelValue: Silkpad.config.three_finger_drag.start_threshold_mm
                valueText: `${Silkpad.config.three_finger_drag.start_threshold_mm.toFixed(1)} mm`
                onUserMoved: v => Silkpad.updateConfig(c => { c.three_finger_drag.start_threshold_mm = Math.round(v * 10) / 10; })
            }

            TrackpadSliderRow {
                enabled: Silkpad.config.three_finger_drag.enabled
                icon: "timer"
                label: Translation.tr("Reposition grace (Drag Lock)")
                from: 0
                to: 650
                stepSize: 20
                modelValue: Silkpad.config.three_finger_drag.drag_lock_ms
                valueText: `${Math.round(Silkpad.config.three_finger_drag.drag_lock_ms)} ms`
                onUserMoved: v => Silkpad.updateConfig(c => { c.three_finger_drag.drag_lock_ms = Math.round(v); })
            }
        }

        ContentSection {
            icon: "front_hand"
            title: Translation.tr("Palm & Jitter Protection")

            ConfigSwitch {
                buttonIcon: "do_not_touch"
                text: Translation.tr("Palm rejection")
                checked: Silkpad.config.palm.enabled
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.palm.enabled)
                        Silkpad.updateConfig(c => { c.palm.enabled = checked; });
                }
            }

            TrackpadSliderRow {
                enabled: Silkpad.config.palm.enabled
                icon: "aspect_ratio"
                label: Translation.tr("Palm area threshold")
                from: 500
                to: 1600
                stepSize: 20
                modelValue: Silkpad.config.palm.palm_major_threshold
                valueText: `${Math.round(Silkpad.config.palm.palm_major_threshold)}`
                onUserMoved: v => Silkpad.updateConfig(c => { c.palm.palm_major_threshold = Math.round(v); })
            }

            TrackpadSliderRow {
                enabled: Silkpad.config.palm.enabled
                icon: "border_horizontal"
                label: Translation.tr("Edge palm margin")
                from: 0
                to: 18
                stepSize: 1
                modelValue: Silkpad.config.palm.edge_margin_mm
                valueText: `${Math.round(Silkpad.config.palm.edge_margin_mm)} mm`
                onUserMoved: v => Silkpad.updateConfig(c => { c.palm.edge_margin_mm = Math.round(v); })
            }
        }
    }

    // =========================================================================
    // TAB 1: SCROLL & ZOOM
    // =========================================================================
    ColumnLayout {
        visible: root.currentTab === 1
        Layout.fillWidth: true
        spacing: 22

        ContentSection {
            icon: "swap_vert"
            title: Translation.tr("Zero-Deadzone Scrolling")

            ConfigRow {
                uniform: true
                ConfigSwitch {
                    buttonIcon: "south"
                    text: Translation.tr("Natural scrolling")
                    checked: Silkpad.config.scroll.natural_scroll
                    onCheckedChanged: {
                        if (Silkpad.ready && checked !== Silkpad.config.scroll.natural_scroll)
                            Silkpad.updateConfig(c => { c.scroll.natural_scroll = checked; });
                    }
                    StyledToolTip {
                        text: Translation.tr("Content tracks finger movement direction like macOS")
                    }
                }
                ConfigSwitch {
                    buttonIcon: "swap_horiz"
                    text: Translation.tr("Horizontal scrolling")
                    checked: Silkpad.config.scroll.horizontal_scroll
                    onCheckedChanged: {
                        if (Silkpad.ready && checked !== Silkpad.config.scroll.horizontal_scroll)
                            Silkpad.updateConfig(c => { c.scroll.horizontal_scroll = checked; });
                    }
                }
            }

            TrackpadSliderRow {
                icon: "speed"
                label: Translation.tr("Scroll speed")
                from: 0.2
                to: 2.5
                stepSize: 0.05
                modelValue: Silkpad.config.scroll.speed
                valueText: `${Silkpad.config.scroll.speed.toFixed(2)}×`
                onUserMoved: v => Silkpad.updateConfig(c => { c.scroll.speed = Math.round(v * 100) / 100; })
            }

            TrackpadSliderRow {
                icon: "straight"
                label: Translation.tr("Soft axis assist")
                from: 0.0
                to: 1.0
                stepSize: 0.05
                modelValue: Silkpad.config.scroll.axis_assist
                valueText: `${Math.round(Silkpad.config.scroll.axis_assist * 100)}%`
                onUserMoved: v => Silkpad.updateConfig(c => { c.scroll.axis_assist = Math.round(v * 100) / 100; })
            }
        }

        ContentSection {
            icon: "air"
            title: Translation.tr("Momentum Inertia")

            ConfigSwitch {
                buttonIcon: "motion_blur"
                text: Translation.tr("Smooth inertial coasting (touch to stop)")
                checked: Silkpad.config.scroll.inertia_enabled
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.scroll.inertia_enabled)
                        Silkpad.updateConfig(c => { c.scroll.inertia_enabled = checked; });
                }
            }

            TrackpadSliderRow {
                enabled: Silkpad.config.scroll.inertia_enabled
                icon: "timelapse"
                label: Translation.tr("Glide duration (τ)")
                from: 120
                to: 750
                stepSize: 10
                modelValue: Silkpad.config.scroll.inertia_decay_ms
                valueText: `${Math.round(Silkpad.config.scroll.inertia_decay_ms)} ms`
                onUserMoved: v => Silkpad.updateConfig(c => { c.scroll.inertia_decay_ms = Math.round(v); })
            }
        }

        ContentSection {
            icon: "pinch"
            title: Translation.tr("Pinch & Smart Zoom")

            ConfigSwitch {
                buttonIcon: "zoom_out_map"
                text: Translation.tr("Two-finger pinch to zoom")
                checked: Silkpad.config.scroll.two_finger_pinch_zoom
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.scroll.two_finger_pinch_zoom)
                        Silkpad.updateConfig(c => { c.scroll.two_finger_pinch_zoom = checked; });
                }
            }

            TrackpadSliderRow {
                enabled: Silkpad.config.scroll.two_finger_pinch_zoom
                icon: "tune"
                label: Translation.tr("Pinch sensitivity")
                from: 0.3
                to: 2.2
                stepSize: 0.05
                modelValue: Silkpad.config.scroll.pinch_sensitivity
                valueText: `${Silkpad.config.scroll.pinch_sensitivity.toFixed(2)}×`
                onUserMoved: v => Silkpad.updateConfig(c => { c.scroll.pinch_sensitivity = Math.round(v * 100) / 100; })
            }

            ConfigSwitch {
                buttonIcon: "zoom_in"
                text: Translation.tr("Smart Zoom (Double-tap with two fingers)")
                checked: Silkpad.config.scroll.smart_zoom_double_tap
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.scroll.smart_zoom_double_tap)
                        Silkpad.updateConfig(c => { c.scroll.smart_zoom_double_tap = checked; });
                }
            }
        }
    }

    // =========================================================================
    // TAB 2: MORE GESTURES (macOS-style Visual Gesture Configurator)
    // =========================================================================
    ColumnLayout {
        visible: root.currentTab === 2
        Layout.fillWidth: true
        spacing: 14

        // Filter bar + Add button
        RowLayout {
            Layout.fillWidth: true
            spacing: 8

            ConfigSelectionArray {
                Layout.fillWidth: true
                currentValue: root.fingerFilter
                onSelected: v => root.fingerFilter = v
                options: [
                    { displayName: Translation.tr("All"), value: 0 },
                    { displayName: Translation.tr("3F"), value: 3 },
                    { displayName: Translation.tr("4F"), value: 4 },
                    { displayName: Translation.tr("5F"), value: 5 },
                    { displayName: Translation.tr("2F"), value: 2 }
                ]
            }

            RippleButtonWithIcon {
                materialIcon: "add"
                mainText: Translation.tr("Add Gesture")
                onClicked: root.addNewRule()
            }
        }

        // Tip when 3-finger drag is enabled
        Rectangle {
            visible: Silkpad.config.three_finger_drag.enabled && (root.fingerFilter === 0 || root.fingerFilter === 3)
            Layout.fillWidth: true
            implicitHeight: tipRow.implicitHeight + 16
            radius: Appearance.rounding.normal
            color: Appearance.colors.colSecondaryContainer
            RowLayout {
                id: tipRow
                anchors.fill: parent
                anchors.margins: 8
                spacing: 8
                MaterialSymbol {
                    text: "info"
                    iconSize: 18
                    color: Appearance.colors.colOnSecondaryContainer
                }
                StyledText {
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    font.pixelSize: Appearance.font.pixelSize.smaller
                    color: Appearance.colors.colOnSecondaryContainer
                    text: Translation.tr("Three-finger drag is currently enabled. Disable it in Point & Click to activate 3-finger swipe gestures.")
                }
            }
        }

        // Gesture Rule Cards
        Repeater {
            model: {
                const _v = Silkpad.configVersion; // trigger reactive refresh
                return root.filteredRules();
            }

            delegate: Rectangle {
                id: ruleCard
                required property var modelData
                required property int index

                property bool isExpanded: root.expandedRuleId === modelData.id

                Layout.fillWidth: true
                implicitHeight: cardCol.implicitHeight + 20
                radius: Appearance.rounding.normal
                color: Appearance.m3colors.m3surfaceContainer
                border.width: isExpanded ? 1.5 : 1
                border.color: isExpanded
                    ? Appearance.colors.colPrimary
                    : Appearance.colors.colOutlineVariant

                ColumnLayout {
                    id: cardCol
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 8

                    // Header row: icon + title + trigger badge + switch + edit toggle
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10

                        Rectangle {
                            Layout.preferredWidth: 38
                            Layout.preferredHeight: 38
                            radius: Appearance.rounding.small
                            color: ruleCard.modelData.enabled
                                ? Appearance.colors.colPrimaryContainer
                                : Appearance.m3colors.m3surfaceContainerHigh
                            MaterialSymbol {
                                anchors.centerIn: parent
                                text: root.gestureIcon(ruleCard.modelData.gesture)
                                iconSize: 22
                                color: ruleCard.modelData.enabled
                                    ? Appearance.colors.colOnPrimaryContainer
                                    : Appearance.colors.colSubtext
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            StyledText {
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                text: ruleCard.modelData.name || Translation.tr("Untitled Gesture")
                                font.weight: Font.Medium
                                color: ruleCard.modelData.enabled
                                    ? Appearance.colors.colOnSurface
                                    : Appearance.colors.colSubtext
                            }
                            RowLayout {
                                spacing: 6
                                Rectangle {
                                    radius: Appearance.rounding.full
                                    implicitHeight: 20
                                    implicitWidth: trigText.implicitWidth + 12
                                    color: Appearance.colors.colSecondaryContainer
                                    StyledText {
                                        id: trigText
                                        anchors.centerIn: parent
                                        font.pixelSize: Appearance.font.pixelSize.smaller - 1
                                        color: Appearance.colors.colOnSecondaryContainer
                                        text: root.gestureLabel(ruleCard.modelData.gesture)
                                    }
                                }
                                Rectangle {
                                    visible: !!(ruleCard.modelData.app && ruleCard.modelData.app.length > 0)
                                    radius: Appearance.rounding.full
                                    implicitHeight: 20
                                    implicitWidth: appText.implicitWidth + 12
                                    color: Appearance.colors.colTertiaryContainer
                                    StyledText {
                                        id: appText
                                        anchors.centerIn: parent
                                        font.pixelSize: Appearance.font.pixelSize.smaller - 1
                                        color: Appearance.colors.colOnTertiaryContainer
                                        text: `App: ${ruleCard.modelData.app || ""}`
                                    }
                                }
                            }
                        }

                        StyledSwitch {
                            checked: !!ruleCard.modelData.enabled
                            onClicked: {
                                const rid = ruleCard.modelData.id;
                                const nextVal = !ruleCard.modelData.enabled;
                                Silkpad.updateConfig(c => {
                                    const r = c.rules.find(x => x.id === rid);
                                    if (r) r.enabled = nextVal;
                                });
                            }
                        }

                        RippleButton {
                            implicitWidth: 34
                            implicitHeight: 34
                            buttonRadius: Appearance.rounding.full
                            onClicked: {
                                root.expandedRuleId = ruleCard.isExpanded ? "" : ruleCard.modelData.id;
                            }
                            contentItem: MaterialSymbol {
                                anchors.centerIn: parent
                                text: ruleCard.isExpanded ? "expand_less" : "tune"
                                iconSize: 20
                                color: Appearance.colors.colOnSurfaceVariant
                            }
                        }
                    }

                    // Quick macOS-style Preset Action selector
                    StyledComboBox {
                        id: actionBox
                        Layout.fillWidth: true
                        textRole: "label"
                        model: root.actionPresets
                        currentIndex: root.presetIndexForAction(ruleCard.modelData.action)
                        onActivated: idx => {
                            const preset = root.actionPresets[idx];
                            if (!preset) return;
                            const rid = ruleCard.modelData.id;
                            const clonedAction = JSON.parse(JSON.stringify(preset.action));
                            Silkpad.updateConfig(c => {
                                const r = c.rules.find(x => x.id === rid);
                                if (r) r.action = clonedAction;
                            });
                            if (preset.id.startsWith("custom_")) {
                                root.expandedRuleId = rid;
                            }
                        }
                    }

                    // Expandable advanced editor drawer
                    ColumnLayout {
                        visible: ruleCard.isExpanded
                        Layout.fillWidth: true
                        Layout.topMargin: 4
                        spacing: 8

                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 1
                            color: Appearance.colors.colOutlineVariant
                        }

                        // Name & Per-App filter
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            MaterialTextField {
                                Layout.fillWidth: true
                                placeholderText: Translation.tr("Rule name")
                                text: ruleCard.modelData.name || ""
                                onEditingFinished: {
                                    const rid = ruleCard.modelData.id;
                                    const val = text;
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (r) r.name = val;
                                    });
                                }
                            }
                            MaterialTextField {
                                Layout.preferredWidth: 190
                                placeholderText: Translation.tr("App class (e.g. firefox|zen)")
                                text: ruleCard.modelData.app || ""
                                onEditingFinished: {
                                    const rid = ruleCard.modelData.id;
                                    const val = text.trim();
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (r) {
                                            if (val.length > 0) r.app = val;
                                            else delete r.app;
                                        }
                                    });
                                }
                            }
                        }

                        // Trigger editor: Fingers + Kind + Direction
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8

                            StyledComboBox {
                                Layout.preferredWidth: 105
                                textRole: "label"
                                model: [
                                    { label: Translation.tr("2 Fingers"), value: 2 },
                                    { label: Translation.tr("3 Fingers"), value: 3 },
                                    { label: Translation.tr("4 Fingers"), value: 4 },
                                    { label: Translation.tr("5 Fingers"), value: 5 }
                                ]
                                currentIndex: Math.max(0, (ruleCard.modelData.gesture.fingers || 4) - 2)
                                onActivated: idx => {
                                    const rid = ruleCard.modelData.id;
                                    const f = idx + 2;
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (r && r.gesture) r.gesture.fingers = f;
                                    });
                                }
                            }

                            StyledComboBox {
                                Layout.preferredWidth: 140
                                textRole: "label"
                                model: [
                                    { label: Translation.tr("Swipe"), value: "swipe" },
                                    { label: Translation.tr("Pinch"), value: "pinch" },
                                    { label: Translation.tr("Tap"), value: "tap" },
                                    { label: Translation.tr("Click"), value: "click" },
                                    { label: Translation.tr("Double Tap"), value: "double_tap" },
                                    { label: Translation.tr("Hold"), value: "hold" }
                                ]
                                currentIndex: {
                                    const kinds = ["swipe", "pinch", "tap", "click", "double_tap", "hold"];
                                    const i = kinds.indexOf(ruleCard.modelData.gesture.kind);
                                    return i >= 0 ? i : 0;
                                }
                                onActivated: idx => {
                                    const kinds = ["swipe", "pinch", "tap", "click", "double_tap", "hold"];
                                    const kind = kinds[idx];
                                    const rid = ruleCard.modelData.id;
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (!r) return;
                                        const f = r.gesture ? r.gesture.fingers : 4;
                                        if (kind === "swipe")
                                            r.gesture = { kind: "swipe", fingers: f, direction: "up" };
                                        else if (kind === "pinch")
                                            r.gesture = { kind: "pinch", fingers: f, direction: "in" };
                                        else
                                            r.gesture = { kind: kind, fingers: f };
                                    });
                                }
                            }

                            StyledComboBox {
                                visible: ruleCard.modelData.gesture.kind === "swipe"
                                Layout.fillWidth: true
                                textRole: "label"
                                model: [
                                    { label: Translation.tr("Left"), value: "left" },
                                    { label: Translation.tr("Right"), value: "right" },
                                    { label: Translation.tr("Up"), value: "up" },
                                    { label: Translation.tr("Down"), value: "down" },
                                    { label: Translation.tr("Horizontal (1:1)"), value: "horizontal" },
                                    { label: Translation.tr("Vertical"), value: "vertical" }
                                ]
                                currentIndex: {
                                    const dirs = ["left", "right", "up", "down", "horizontal", "vertical"];
                                    const i = dirs.indexOf(ruleCard.modelData.gesture.direction);
                                    return i >= 0 ? i : 0;
                                }
                                onActivated: idx => {
                                    const dirs = ["left", "right", "up", "down", "horizontal", "vertical"];
                                    const rid = ruleCard.modelData.id;
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (r && r.gesture) r.gesture.direction = dirs[idx];
                                    });
                                }
                            }

                            StyledComboBox {
                                visible: ruleCard.modelData.gesture.kind === "pinch"
                                Layout.fillWidth: true
                                textRole: "label"
                                model: [
                                    { label: Translation.tr("Pinch In"), value: "in" },
                                    { label: Translation.tr("Spread Out"), value: "out" }
                                ]
                                currentIndex: ruleCard.modelData.gesture.direction === "out" ? 1 : 0
                                onActivated: idx => {
                                    const rid = ruleCard.modelData.id;
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (r && r.gesture) r.gesture.direction = idx === 1 ? "out" : "in";
                                    });
                                }
                            }
                        }

                        // Action-specific parameter editors
                        RowLayout {
                            visible: ruleCard.modelData.action.type === "hyprland_dispatch"
                            Layout.fillWidth: true
                            spacing: 8
                            MaterialTextField {
                                Layout.preferredWidth: 180
                                placeholderText: Translation.tr("Dispatcher (e.g. workspace)")
                                text: ruleCard.modelData.action.dispatcher || ""
                                onEditingFinished: {
                                    const rid = ruleCard.modelData.id;
                                    const val = text.trim();
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (r && r.action) r.action.dispatcher = val;
                                    });
                                }
                            }
                            MaterialTextField {
                                Layout.fillWidth: true
                                placeholderText: Translation.tr("Arguments (e.g. r+1)")
                                text: ruleCard.modelData.action.args || ""
                                onEditingFinished: {
                                    const rid = ruleCard.modelData.id;
                                    const val = text.trim();
                                    Silkpad.updateConfig(c => {
                                        const r = c.rules.find(x => x.id === rid);
                                        if (r && r.action) r.action.args = val;
                                    });
                                }
                            }
                        }

                        MaterialTextField {
                            visible: ruleCard.modelData.action.type === "key_combo"
                            Layout.fillWidth: true
                            placeholderText: Translation.tr("Keys separated by +, e.g. LEFTALT+LEFT")
                            text: (ruleCard.modelData.action.keys || []).join("+")
                            onEditingFinished: {
                                const rid = ruleCard.modelData.id;
                                const parts = text.split("+").map(s => s.trim().toUpperCase()).filter(s => s.length > 0);
                                Silkpad.updateConfig(c => {
                                    const r = c.rules.find(x => x.id === rid);
                                    if (r && r.action) r.action.keys = parts;
                                });
                            }
                        }

                        MaterialTextField {
                            visible: ruleCard.modelData.action.type === "command"
                            Layout.fillWidth: true
                            placeholderText: Translation.tr("Shell command, e.g. kitty")
                            text: ruleCard.modelData.action.command || ""
                            onEditingFinished: {
                                const rid = ruleCard.modelData.id;
                                const val = text;
                                Silkpad.updateConfig(c => {
                                    const r = c.rules.find(x => x.id === rid);
                                    if (r && r.action) r.action.command = val;
                                });
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            Item { Layout.fillWidth: true }
                            RippleButtonWithIcon {
                                materialIcon: "delete"
                                mainText: Translation.tr("Delete Rule")
                                onClicked: {
                                    const rid = ruleCard.modelData.id;
                                    root.expandedRuleId = "";
                                    Silkpad.updateConfig(c => {
                                        c.rules = c.rules.filter(x => x.id !== rid);
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // =========================================================================
    // TAB 3: FEEL & TUNING + DIAGNOSTICS
    // =========================================================================
    ColumnLayout {
        visible: root.currentTab === 3
        Layout.fillWidth: true
        spacing: 22

        ContentSection {
            icon: "auto_awesome"
            title: Translation.tr("Fluid Gesture Physics")

            ConfigSwitch {
                buttonIcon: "swap_horiz"
                text: Translation.tr("Natural workspace swipe direction")
                checked: Silkpad.config.gestures.natural_swipe
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.gestures.natural_swipe)
                        Silkpad.updateConfig(c => { c.gestures.natural_swipe = checked; });
                }
            }

            TrackpadSliderRow {
                icon: "linear_scale"
                label: Translation.tr("1:1 Workspace swipe travel")
                from: 0.5
                to: 2.0
                stepSize: 0.05
                modelValue: Silkpad.config.gestures.workspace_swipe_scale
                valueText: `${Silkpad.config.gestures.workspace_swipe_scale.toFixed(2)}×`
                onUserMoved: v => Silkpad.updateConfig(c => { c.gestures.workspace_swipe_scale = Math.round(v * 100) / 100; })
            }

            TrackpadSliderRow {
                icon: "straighten"
                label: Translation.tr("Deliberate swipe distance")
                from: 8
                to: 35
                stepSize: 1
                modelValue: Silkpad.config.gestures.swipe_commit_mm
                valueText: `${Math.round(Silkpad.config.gestures.swipe_commit_mm)} mm`
                onUserMoved: v => Silkpad.updateConfig(c => { c.gestures.swipe_commit_mm = Math.round(v); })
            }

            TrackpadSliderRow {
                icon: "flash_on"
                label: Translation.tr("Quick flick velocity")
                from: 70
                to: 350
                stepSize: 5
                modelValue: Silkpad.config.gestures.flick_velocity_mm_s
                valueText: `${Math.round(Silkpad.config.gestures.flick_velocity_mm_s)} mm/s`
                onUserMoved: v => Silkpad.updateConfig(c => { c.gestures.flick_velocity_mm_s = Math.round(v); })
            }

            TrackpadSliderRow {
                icon: "close_fullscreen"
                label: Translation.tr("4F/5F pinch threshold")
                from: 0.10
                to: 0.40
                stepSize: 0.02
                modelValue: Silkpad.config.gestures.pinch_commit_delta
                valueText: `${Math.round(Silkpad.config.gestures.pinch_commit_delta * 100)}%`
                onUserMoved: v => Silkpad.updateConfig(c => { c.gestures.pinch_commit_delta = Math.round(v * 100) / 100; })
            }

            TrackpadSliderRow {
                icon: "hourglass_top"
                label: Translation.tr("Landing settle window")
                from: 0
                to: 60
                stepSize: 2
                modelValue: Silkpad.config.gestures.landing_settle_ms
                valueText: `${Math.round(Silkpad.config.gestures.landing_settle_ms)} ms`
                onUserMoved: v => Silkpad.updateConfig(c => { c.gestures.landing_settle_ms = Math.round(v); })
            }

            TrackpadSliderRow {
                icon: "shield"
                label: Translation.tr("Lift-off anti-bounce guard")
                from: 0
                to: 180
                stepSize: 5
                modelValue: Silkpad.config.palm.lift_guard_ms
                valueText: `${Math.round(Silkpad.config.palm.lift_guard_ms)} ms`
                onUserMoved: v => Silkpad.updateConfig(c => { c.palm.lift_guard_ms = Math.round(v); })
            }
        }

        ContentSection {
            icon: "memory"
            title: Translation.tr("Output Backend & Service")

            ContentSubsection {
                title: Translation.tr("Input injection path")
                ConfigSelectionArray {
                    currentValue: Silkpad.config.output_backend
                    onSelected: v => Silkpad.updateConfig(c => { c.output_backend = v; })
                    options: [
                        { displayName: Translation.tr("Auto (Hyprland Native)"), icon: "bolt", value: "auto" },
                        { displayName: Translation.tr("Hyprland Plugin"), icon: "extension", value: "hyprland" },
                        { displayName: Translation.tr("uinput Fallback"), icon: "usb", value: "uinput" }
                    ]
                }
            }

            ConfigSwitch {
                buttonIcon: "lock"
                text: Translation.tr("Exclusive device grab (bypass libinput)")
                checked: Silkpad.config.grab_device
                onCheckedChanged: {
                    if (Silkpad.ready && checked !== Silkpad.config.grab_device)
                        Silkpad.updateConfig(c => { c.grab_device = checked; });
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                RippleButtonWithIcon {
                    Layout.fillWidth: true
                    materialIcon: "extension"
                    mainText: Translation.tr("Load Hyprland Plugin")
                    onClicked: Silkpad.loadHyprPlugin()
                }
                RippleButtonWithIcon {
                    Layout.fillWidth: true
                    materialIcon: "refresh"
                    mainText: Translation.tr("Restart silkpadd")
                    onClicked: Silkpad.restartDaemon()
                }
            }
        }

        ContentSection {
            icon: "history"
            title: Translation.tr("Live Gesture Activity")

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: Math.max(70, eventsCol.implicitHeight + 16)
                radius: Appearance.rounding.normal
                color: Appearance.m3colors.m3surfaceContainer
                border.width: 1
                border.color: Appearance.colors.colOutlineVariant

                ColumnLayout {
                    id: eventsCol
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 6

                    StyledText {
                        visible: !Silkpad.recentEvents || Silkpad.recentEvents.length === 0
                        text: Translation.tr("Perform a multi-finger swipe, pinch, or tap on your Magic Trackpad to see live recognition events here.")
                        wrapMode: Text.WordWrap
                        Layout.fillWidth: true
                        color: Appearance.colors.colSubtext
                        font.pixelSize: Appearance.font.pixelSize.smaller
                    }

                    Repeater {
                        model: (Silkpad.recentEvents || []).slice(0, 8)
                        delegate: RowLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: 8
                            MaterialSymbol {
                                text: "check_circle"
                                iconSize: 16
                                color: Appearance.colors.colPrimary
                            }
                            StyledText {
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                font.pixelSize: Appearance.font.pixelSize.smaller
                                color: Appearance.colors.colOnSurface
                                text: `${modelData.trigger_label} → ${modelData.rule_name} (${modelData.action_label})`
                            }
                            StyledText {
                                visible: modelData.velocity_mm_s > 1
                                font.pixelSize: Appearance.font.pixelSize.smaller
                                font.family: Appearance.font.family.numbers
                                color: Appearance.colors.colSubtext
                                text: `${Math.round(modelData.velocity_mm_s)} mm/s`
                            }
                        }
                    }
                }
            }
        }
    }
}
