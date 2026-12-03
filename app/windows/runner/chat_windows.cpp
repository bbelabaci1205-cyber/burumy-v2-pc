// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 새 창에서 열기 (PC app). See chat_windows.h.
#include "chat_windows.h"

#include <flutter/standard_method_codec.h>

#include <algorithm>

// Flutter's Windows library has these (it uses them for its own coming
// multi-window support) but keeps them out of the public header for now.
extern "C" {
typedef struct {
  int width;
  int height;
} FlutterDesktopViewControllerProperties;

FLUTTER_EXPORT FlutterDesktopViewControllerRef
FlutterDesktopEngineCreateViewController(
    FlutterDesktopEngineRef engine,
    const FlutterDesktopViewControllerProperties* properties);

FLUTTER_EXPORT FlutterDesktopEngineRef
FlutterDesktopEngineForId(int64_t engine_id);
}

namespace {

constexpr UINT_PTR kShowTimer = 1;

std::wstring Wide(const std::string& s) {
  if (s.empty()) return std::wstring();
  int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()),
                              nullptr, 0);
  std::wstring out(static_cast<size_t>(n), L'\0');
  MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()),
                      out.data(), n);
  return out;
}

const flutter::EncodableValue* Arg(const flutter::EncodableMap& m,
                                   const char* key) {
  auto it = m.find(flutter::EncodableValue(key));
  return it == m.end() ? nullptr : &it->second;
}

int64_t IntArg(const flutter::EncodableMap& m, const char* key,
               int64_t fallback) {
  const auto* v = Arg(m, key);
  if (v == nullptr) return fallback;
  if (const auto* i = std::get_if<int32_t>(v)) return *i;
  if (const auto* l = std::get_if<int64_t>(v)) return *l;
  return fallback;
}

std::string StringArg(const flutter::EncodableMap& m, const char* key) {
  const auto* v = Arg(m, key);
  if (v == nullptr) return std::string();
  if (const auto* s = std::get_if<std::string>(v)) return *s;
  return std::string();
}

bool BoolArg(const flutter::EncodableMap& m, const char* key) {
  const auto* v = Arg(m, key);
  if (v == nullptr) return false;
  if (const auto* b = std::get_if<bool>(v)) return *b;
  return false;
}

void ShowOnFirstFrame(void* user_data) {
  HWND hwnd = static_cast<HWND>(user_data);
  if (IsWindow(hwnd) && !IsWindowVisible(hwnd)) {
    ShowWindow(hwnd, SW_SHOWNORMAL);
    SetForegroundWindow(hwnd);
  }
}

}  // namespace

// ---------------------------------------------------------------- ChatWindow

ChatWindow::ChatWindow(ChatWindows* owner, FlutterDesktopEngineRef engine)
    : owner_(owner), engine_(engine) {}

ChatWindow::~ChatWindow() {
  // Win32Window's own destructor can't reach OnDestroy any more.
  Destroy();
}

bool ChatWindow::OnCreate() {
  if (!Win32Window::OnCreate()) return false;
  RECT frame = GetClientArea();
  FlutterDesktopViewControllerProperties props = {};
  props.width = frame.right - frame.left;
  props.height = frame.bottom - frame.top;
  controller_ = FlutterDesktopEngineCreateViewController(engine_, &props);
  if (controller_ == nullptr) return false;
  view_id_ = FlutterDesktopViewControllerGetViewId(controller_);
  SetChildContent(
      FlutterDesktopViewGetHWND(FlutterDesktopViewControllerGetView(controller_)));
  // Show once Flutter has drawn (no black flash); the timer is a fallback
  // in case the frame went to another window first.
  FlutterDesktopEngineSetNextFrameCallback(engine_, ShowOnFirstFrame,
                                           GetHandle());
  FlutterDesktopViewControllerForceRedraw(controller_);
  SetTimer(GetHandle(), kShowTimer, 400, nullptr);
  return true;
}

void ChatWindow::OnDestroy() {
  if (controller_ != nullptr) {
    FlutterDesktopViewControllerDestroy(controller_);
    controller_ = nullptr;
  }
  if (!told_closed_) {
    told_closed_ = true;
    owner_->Closed(this);
  }
  Win32Window::OnDestroy();
}

LRESULT ChatWindow::MessageHandler(HWND hwnd, UINT const message,
                                   WPARAM const wparam,
                                   LPARAM const lparam) noexcept {
  if (controller_ != nullptr) {
    LRESULT result;
    if (FlutterDesktopViewControllerHandleTopLevelWindowProc(
            controller_, hwnd, message, wparam, lparam, &result)) {
      return result;
    }
  }
  switch (message) {
    case WM_TIMER:
      if (wparam == kShowTimer) {
        KillTimer(hwnd, kShowTimer);
        ShowOnFirstFrame(hwnd);
        return 0;
      }
      break;
    case WM_ACTIVATE:
      if (LOWORD(wparam) != WA_INACTIVE) owner_->Activated(view_id_);
      break;
    case WM_GETMINMAXINFO: {
      // Small enough to sit beside other windows, big enough for a chat.
      const double scale = FlutterDesktopGetDpiForHWND(hwnd) / 96.0;
      auto* info = reinterpret_cast<MINMAXINFO*>(lparam);
      info->ptMinTrackSize.x = static_cast<LONG>(340 * scale);
      info->ptMinTrackSize.y = static_cast<LONG>(460 * scale);
      return 0;
    }
    case WM_FONTCHANGE:
      FlutterDesktopEngineReloadSystemFonts(engine_);
      break;
  }
  return Win32Window::MessageHandler(hwnd, message, wparam, lparam);
}

namespace {
void Cover(HWND hwnd, bool on) {
  if (on) {
    if (!SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)) {
      SetWindowDisplayAffinity(hwnd, WDA_MONITOR);
    }
  } else {
    SetWindowDisplayAffinity(hwnd, WDA_NONE);
  }
}
}  // namespace

// --------------------------------------------------------------- ChatWindows

ChatWindows::ChatWindows(flutter::BinaryMessenger* messenger, HWND main_window)
    : main_window_(main_window) {
  channel_ = std::make_unique<flutter::MethodChannel<flutter::EncodableValue>>(
      messenger, "app.burumy/windows",
      &flutter::StandardMethodCodec::GetInstance());
  channel_->SetMethodCallHandler([this](const auto& call, auto result) {
    Handle(call, std::move(result));
  });
}

ChatWindows::~ChatWindows() {
  if (channel_) channel_->SetMethodCallHandler(nullptr);
  CloseAll();
}

void ChatWindows::CloseAll() {
  // Taken out first, so a closing window doesn't report back to Dart.
  auto all = std::move(windows_);
  windows_.clear();
  for (auto& entry : all) entry.second->Destroy();
  all.clear();
  closed_.clear();
}

ChatWindow* ChatWindows::Find(int64_t view_id) {
  auto it = windows_.find(view_id);
  return it == windows_.end() ? nullptr : it->second.get();
}

void ChatWindows::SetSecure(bool on) {
  secure_ = on;
  for (auto& entry : windows_) Cover(entry.second->GetHandle(), on);
}

void ChatWindows::Activated(int64_t view_id) {
  if (!channel_) return;
  channel_->InvokeMethod(
      "activated",
      std::make_unique<flutter::EncodableValue>(flutter::EncodableValue(view_id)));
}

void ChatWindows::Closed(ChatWindow* window) {
  for (auto it = windows_.begin(); it != windows_.end(); ++it) {
    if (it->second.get() != window) continue;
    int64_t id = it->first;
    closed_.push_back(std::move(it->second));
    windows_.erase(it);
    channel_->InvokeMethod(
        "closed",
        std::make_unique<flutter::EncodableValue>(flutter::EncodableValue(id)));
    return;
  }
}

void ChatWindows::Handle(
    const flutter::MethodCall<flutter::EncodableValue>& call,
    std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result) {
  // Windows the person closed are freed here, outside their own handlers.
  closed_.clear();
  static const flutter::EncodableMap kNone;
  const auto* map = std::get_if<flutter::EncodableMap>(call.arguments());
  const flutter::EncodableMap& args = map ? *map : kNone;
  const std::string& method = call.method_name();

  if (method == "open") {
    FlutterDesktopEngineRef engine =
        FlutterDesktopEngineForId(IntArg(args, "engine", 0));
    if (engine == nullptr) {
      result->Error("no-engine");
      return;
    }
    auto window = std::make_unique<ChatWindow>(this, engine);
    const int width = static_cast<int>(IntArg(args, "width", 480));
    const int height = static_cast<int>(IntArg(args, "height", 720));
    // Made hidden at the top-left, then moved into place before it shows.
    if (!window->Create(Wide(StringArg(args, "title")), Win32Window::Point(0, 0),
                        Win32Window::Size(width, height))) {
      result->Error("create-failed");
      return;
    }
    HWND hwnd = window->GetHandle();
    // Where: under the mouse when a chat was dragged out of the list,
    // otherwise a little right and down from the main window (each new
    // window one step further, like Windows does).
    POINT at = {};
    RECT main_rect = {};
    GetWindowRect(main_window_, &main_rect);
    if (BoolArg(args, "atCursor")) {
      GetCursorPos(&at);
    } else {
      const int step = 28 * (opened_ % 8);
      at = {main_rect.left + 80 + step, main_rect.top + 60 + step};
    }
    opened_++;
    HMONITOR monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
    const double scale = FlutterDesktopGetDpiForMonitor(monitor) / 96.0;
    int w = static_cast<int>(width * scale);
    int h = static_cast<int>(height * scale);
    int x = static_cast<int>(at.x), y = static_cast<int>(at.y);
    if (BoolArg(args, "atCursor")) {
      // The mouse ends up on the window's title, near its left end.
      x -= static_cast<int>(60 * scale);
      y -= static_cast<int>(14 * scale);
    }
    MONITORINFO info = {};
    info.cbSize = sizeof(MONITORINFO);
    if (GetMonitorInfo(monitor, &info)) {
      const RECT& work = info.rcWork;
      const int left = static_cast<int>(work.left);
      const int top = static_cast<int>(work.top);
      const int right = static_cast<int>(work.right);
      const int bottom = static_cast<int>(work.bottom);
      w = std::min(w, right - left);
      h = std::min(h, bottom - top);
      x = std::clamp(x, left, right - w);
      y = std::clamp(y, top, bottom - h);
    }
    SetWindowPos(hwnd, nullptr, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    if (secure_) Cover(hwnd, true);
    const int64_t id = window->view_id();
    windows_[id] = std::move(window);
    result->Success(flutter::EncodableValue(id));
    return;
  }

  ChatWindow* window = Find(IntArg(args, "view", -1));
  if (method == "focus") {
    if (window != nullptr) {
      HWND hwnd = window->GetHandle();
      if (IsIconic(hwnd)) ShowWindow(hwnd, SW_RESTORE);
      SetForegroundWindow(hwnd);
    }
    result->Success(flutter::EncodableValue(window != nullptr));
  } else if (method == "title") {
    if (window != nullptr) {
      SetWindowTextW(window->GetHandle(), Wide(StringArg(args, "title")).c_str());
    }
    result->Success();
  } else if (method == "close") {
    if (window != nullptr) window->Destroy();
    result->Success();
  } else {
    result->NotImplemented();
  }
}
