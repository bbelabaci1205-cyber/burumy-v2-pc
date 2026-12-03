// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 새 창에서 열기 (PC app): a chat in its own window, like Telegram Desktop.
// Every window is one more view of the SAME Flutter engine, so they share
// one Dart program: the same login, chats and settings, and a message sent
// in one window shows in the other at once. Nothing new is downloaded; this
// uses only what ships inside Flutter's own Windows library.
#ifndef RUNNER_CHAT_WINDOWS_H_
#define RUNNER_CHAT_WINDOWS_H_

#include <flutter/binary_messenger.h>
#include <flutter/encodable_value.h>
#include <flutter/method_channel.h>
#include <flutter_windows.h>
#include <windows.h>

#include <cstdint>
#include <map>
#include <memory>
#include <string>
#include <vector>

#include "win32_window.h"

class ChatWindows;

// One extra window holding one Flutter view.
class ChatWindow : public Win32Window {
 public:
  ChatWindow(ChatWindows* owner, FlutterDesktopEngineRef engine);
  ~ChatWindow() override;

  int64_t view_id() const { return view_id_; }

 protected:
  bool OnCreate() override;
  void OnDestroy() override;
  LRESULT MessageHandler(HWND window, UINT const message, WPARAM const wparam,
                         LPARAM const lparam) noexcept override;

 private:
  ChatWindows* owner_;
  FlutterDesktopEngineRef engine_;
  FlutterDesktopViewControllerRef controller_ = nullptr;
  int64_t view_id_ = -1;
  bool told_closed_ = false;
};

// Opens, focuses and closes the extra windows; talks to Dart over the
// 'app.burumy/windows' channel.
class ChatWindows {
 public:
  ChatWindows(flutter::BinaryMessenger* messenger, HWND main_window);
  ~ChatWindows();

  // Closes every extra window (the main window is going away).
  void CloseAll();

  // A window came to the front (0 = the main window).
  void Activated(int64_t view_id);

  // Called by a ChatWindow as it goes away.
  void Closed(ChatWindow* window);

  // 캡처 막기: hides every chat window from screenshots and recording too
  // (windows opened later start hidden as well).
  void SetSecure(bool on);
  bool secure() const { return secure_; }

 private:
  void Handle(const flutter::MethodCall<flutter::EncodableValue>& call,
              std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>
                  result);
  ChatWindow* Find(int64_t view_id);

  std::unique_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel_;
  HWND main_window_;
  std::map<int64_t, std::unique_ptr<ChatWindow>> windows_;
  // Windows that closed themselves; freed later, outside their own
  // message handler.
  std::vector<std::unique_ptr<ChatWindow>> closed_;
  int opened_ = 0;
  bool secure_ = false;
};

#endif  // RUNNER_CHAT_WINDOWS_H_
