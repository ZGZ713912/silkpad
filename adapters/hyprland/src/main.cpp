#include <hyprland/src/Compositor.hpp>
#include <hyprland/src/devices/IPointer.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/managers/input/UnifiedWorkspaceSwipeGesture.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>

#include <wayland-server-core.h>

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <string>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

namespace {

HANDLE             g_pHandle        = nullptr;
SP<IPointer>       g_pPointer       = nullptr;
int                g_sockFd         = -1;
wl_event_source*   g_fdSource       = nullptr;
wl_event_source*   g_reconnectTimer = nullptr;
std::string        g_readBuf;
bool               g_wsSwipeActive  = false;

class CSilkpadPointer : public IPointer {
  public:
    CSilkpadPointer() {
        m_deviceName   = "silkpad-native";
        m_hlName       = "silkpad-native";
        m_isTouchpad   = true;
        m_scrollFactor = 1.0f;
    }

    bool                     isVirtual() const override { return true; }
    SP<Aquamarine::IPointer> aq() override { return nullptr; }
};

uint32_t nowMs() {
    using namespace std::chrono;
    return static_cast<uint32_t>(
        duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count());
}

std::string socketPath() {
    const char* xdg = std::getenv("XDG_RUNTIME_DIR");
    if (xdg && xdg[0] != '\0') {
        return std::string(xdg) + "/silkpad-hypr.sock";
    }
    return "/tmp/silkpad-hypr-" + std::to_string(getuid()) + ".sock";
}

void disconnectSocket() {
    if (g_wsSwipeActive && g_pUnifiedWorkspaceSwipe) {
        g_pUnifiedWorkspaceSwipe->cancel();
        g_wsSwipeActive = false;
    }
    if (g_fdSource) {
        wl_event_source_remove(g_fdSource);
        g_fdSource = nullptr;
    }
    if (g_sockFd >= 0) {
        close(g_sockFd);
        g_sockFd = -1;
    }
    g_readBuf.clear();
}

void handleLine(const std::string& line) {
    if (line.empty() || !g_pPointer || !g_pInputManager)
        return;

    const uint32_t t = nowMs();

    if (line.rfind("M ", 0) == 0) {
        double dx = 0.0, dy = 0.0;
        if (std::sscanf(line.c_str() + 2, "%lf %lf", &dx, &dy) == 2) {
            IPointer::SMotionEvent ev;
            ev.timeMs  = t;
            ev.delta   = {dx, dy};
            ev.unaccel = {dx, dy};
            ev.mouse   = false;
            ev.device  = g_pPointer;
            g_pPointer->m_pointerEvents.motion.emit(ev);
            g_pPointer->m_pointerEvents.frame.emit();
        }
        return;
    }

    if (line.rfind("B ", 0) == 0) {
        unsigned int code    = 0;
        int          pressed = 0;
        if (std::sscanf(line.c_str() + 2, "%u %d", &code, &pressed) == 2) {
            IPointer::SButtonEvent ev;
            ev.timeMs = t;
            ev.button = code;
            ev.state  = pressed ? WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED;
            ev.mouse  = false;
            g_pPointer->m_pointerEvents.button.emit(ev);
            g_pPointer->m_pointerEvents.frame.emit();
        }
        return;
    }

    if (line.rfind("W ", 0) == 0) {
        double dx = 0.0, dy = 0.0;
        int    src = 1;
        if (std::sscanf(line.c_str() + 2, "%lf %lf %d", &dx, &dy, &src) == 3) {
            const auto axisSource =
                (src == 2) ? WL_POINTER_AXIS_SOURCE_CONTINUOUS : WL_POINTER_AXIS_SOURCE_FINGER;
            bool emitted = false;
            if (std::abs(dy) > 1e-6) {
                IPointer::SAxisEvent ev;
                ev.timeMs        = t;
                ev.source        = axisSource;
                ev.axis          = WL_POINTER_AXIS_VERTICAL_SCROLL;
                ev.delta         = dy;
                ev.deltaDiscrete = 0;
                ev.mouse         = false;
                g_pPointer->m_pointerEvents.axis.emit(ev);
                emitted = true;
            }
            if (std::abs(dx) > 1e-6) {
                IPointer::SAxisEvent ev;
                ev.timeMs        = t;
                ev.source        = axisSource;
                ev.axis          = WL_POINTER_AXIS_HORIZONTAL_SCROLL;
                ev.delta         = dx;
                ev.deltaDiscrete = 0;
                ev.mouse         = false;
                g_pPointer->m_pointerEvents.axis.emit(ev);
                emitted = true;
            }
            if (emitted)
                g_pPointer->m_pointerEvents.frame.emit();
        }
        return;
    }

    if (line == "WS") {
        // Explicit scroll stop (delta = 0, finger source) tells Wayland clients scrolling ended.
        IPointer::SAxisEvent ev;
        ev.timeMs        = t;
        ev.source        = WL_POINTER_AXIS_SOURCE_FINGER;
        ev.axis          = WL_POINTER_AXIS_VERTICAL_SCROLL;
        ev.delta         = 0.0;
        ev.deltaDiscrete = 0;
        ev.mouse         = false;
        g_pPointer->m_pointerEvents.axis.emit(ev);
        g_pPointer->m_pointerEvents.frame.emit();
        return;
    }

    if (line.rfind("SB ", 0) == 0) {
        unsigned int fingers = 3;
        if (std::sscanf(line.c_str() + 3, "%u", &fingers) == 1) {
            IPointer::SSwipeBeginEvent ev;
            ev.timeMs  = t;
            ev.fingers = fingers;
            g_pPointer->m_pointerEvents.swipeBegin.emit(ev);
        }
        return;
    }

    if (line.rfind("SU ", 0) == 0) {
        unsigned int fingers = 3;
        double       dx = 0.0, dy = 0.0;
        if (std::sscanf(line.c_str() + 3, "%u %lf %lf", &fingers, &dx, &dy) == 3) {
            IPointer::SSwipeUpdateEvent ev;
            ev.timeMs  = t;
            ev.fingers = fingers;
            ev.delta   = {dx, dy};
            g_pPointer->m_pointerEvents.swipeUpdate.emit(ev);
        }
        return;
    }

    if (line.rfind("SE ", 0) == 0) {
        int cancelled = 0;
        if (std::sscanf(line.c_str() + 3, "%d", &cancelled) == 1) {
            IPointer::SSwipeEndEvent ev;
            ev.timeMs    = t;
            ev.cancelled = (cancelled != 0);
            g_pPointer->m_pointerEvents.swipeEnd.emit(ev);
        }
        return;
    }

    if (line.rfind("PB ", 0) == 0) {
        unsigned int fingers = 2;
        if (std::sscanf(line.c_str() + 3, "%u", &fingers) == 1) {
            IPointer::SPinchBeginEvent ev;
            ev.timeMs  = t;
            ev.fingers = fingers;
            g_pPointer->m_pointerEvents.pinchBegin.emit(ev);
        }
        return;
    }

    if (line.rfind("PU ", 0) == 0) {
        unsigned int fingers = 2;
        double       dx = 0.0, dy = 0.0, scale = 1.0, rot = 0.0;
        if (std::sscanf(line.c_str() + 3, "%u %lf %lf %lf %lf", &fingers, &dx, &dy, &scale, &rot) == 5) {
            IPointer::SPinchUpdateEvent ev;
            ev.timeMs   = t;
            ev.fingers  = fingers;
            ev.delta    = {dx, dy};
            ev.scale    = scale;
            ev.rotation = rot;
            g_pPointer->m_pointerEvents.pinchUpdate.emit(ev);
        }
        return;
    }

    if (line.rfind("PE ", 0) == 0) {
        int cancelled = 0;
        if (std::sscanf(line.c_str() + 3, "%d", &cancelled) == 1) {
            IPointer::SPinchEndEvent ev;
            ev.timeMs    = t;
            ev.cancelled = (cancelled != 0);
            g_pPointer->m_pointerEvents.pinchEnd.emit(ev);
        }
        return;
    }

    if (line == "WSB" && g_pUnifiedWorkspaceSwipe) {
        g_pUnifiedWorkspaceSwipe->begin();
        g_wsSwipeActive = true;
        return;
    }

    if (line.rfind("WSU ", 0) == 0 && g_pUnifiedWorkspaceSwipe && g_wsSwipeActive) {
        double delta = 0.0;
        if (std::sscanf(line.c_str() + 4, "%lf", &delta) == 1) {
            g_pUnifiedWorkspaceSwipe->update(delta);
        }
        return;
    }

    if (line == "WSE" && g_pUnifiedWorkspaceSwipe && g_wsSwipeActive) {
        g_pUnifiedWorkspaceSwipe->end();
        g_wsSwipeActive = false;
        return;
    }

    if (line == "WSC" && g_pUnifiedWorkspaceSwipe && g_wsSwipeActive) {
        g_pUnifiedWorkspaceSwipe->cancel();
        g_wsSwipeActive = false;
        return;
    }
}

int onSocketReadable(int fd, uint32_t mask, void*) {
    if (mask & (WL_EVENT_HANGUP | WL_EVENT_ERROR)) {
        disconnectSocket();
        return 0;
    }

    char buf[4096];
    for (;;) {
        ssize_t n = read(fd, buf, sizeof(buf));
        if (n > 0) {
            g_readBuf.append(buf, static_cast<size_t>(n));
            size_t pos = 0;
            while ((pos = g_readBuf.find('\n')) != std::string::npos) {
                std::string line = g_readBuf.substr(0, pos);
                g_readBuf.erase(0, pos + 1);
                handleLine(line);
            }
            if (g_readBuf.size() > 65536)
                g_readBuf.clear();
        } else if (n == 0) {
            disconnectSocket();
            break;
        } else {
            if (errno == EAGAIN || errno == EWOULDBLOCK)
                break;
            disconnectSocket();
            break;
        }
    }
    return 0;
}

void tryConnect() {
    if (g_sockFd >= 0 || !g_pCompositor || !g_pCompositor->m_wlEventLoop)
        return;

    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (fd < 0)
        return;

    sockaddr_un addr{};
    addr.sun_family       = AF_UNIX;
    const std::string p   = socketPath();
    if (p.size() >= sizeof(addr.sun_path)) {
        close(fd);
        return;
    }
    std::strncpy(addr.sun_path, p.c_str(), sizeof(addr.sun_path) - 1);

    if (connect(fd, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) < 0) {
        close(fd);
        return;
    }

    g_sockFd   = fd;
    g_fdSource = wl_event_loop_add_fd(g_pCompositor->m_wlEventLoop, g_sockFd, WL_EVENT_READABLE,
                                      onSocketReadable, nullptr);
}

int onReconnectTimer(void*) {
    if (g_sockFd < 0)
        tryConnect();
    if (g_reconnectTimer)
        wl_event_source_timer_update(g_reconnectTimer, 1500);
    return 0;
}

} // namespace

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    g_pHandle = handle;

    const std::string HASH        = __hyprland_api_get_hash();
    const std::string CLIENT_HASH = __hyprland_api_get_client_hash();
    if (HASH != CLIENT_HASH) {
        HyprlandAPI::addNotification(handle, "[silkpad] Hyprland version mismatch; rebuild plugin",
                                     CHyprColor{1.0, 0.3, 0.3, 1.0}, 5000);
        throw std::runtime_error("[silkpad] Hyprland version mismatch");
    }

    auto ptr      = makeShared<CSilkpadPointer>();
    ptr->m_self   = ptr;
    g_pPointer    = ptr;
    g_pInputManager->newMouse(g_pPointer);

    if (g_pCompositor && g_pCompositor->m_wlEventLoop) {
        g_reconnectTimer =
            wl_event_loop_add_timer(g_pCompositor->m_wlEventLoop, onReconnectTimer, nullptr);
        tryConnect();
        if (g_reconnectTimer)
            wl_event_source_timer_update(g_reconnectTimer, 1500);
    }

    return {"silkpad", "macOS-grade trackpad native input & 1:1 workspace swipe bridge", "silkpad",
            "0.1.0"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    disconnectSocket();
    if (g_reconnectTimer) {
        wl_event_source_remove(g_reconnectTimer);
        g_reconnectTimer = nullptr;
    }
    if (g_pPointer) {
        g_pPointer->m_events.destroy.emit();
        if (g_pInputManager)
            g_pInputManager->destroyPointer(g_pPointer);
        g_pPointer.reset();
    }
}
