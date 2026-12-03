// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 새 창에서 열기 (PC app, Eric 2026-12-03): a chat in a window of its own,
// as in Telegram Desktop. Two ways in:
//  1. right-click a chat in the list > 새 창에서 열기;
//  2. hold the left mouse button on a chat, drag it out of the window and
//     let go: the new window opens where the mouse is.
// Every window is one more view of the same running app (Flutter's
// multi-view), so all windows share one login, one chat list and one set
// of settings: a message sent in one window shows in the other at once.
// The Windows side is app/windows/runner/chat_windows.cpp.
import 'dart:async';
import 'dart:io' show Platform;
import 'dart:ui' show FlutterView, PlatformDispatcher;

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart' show kIsWeb, visibleForTesting;
import 'package:flutter/gestures.dart' show PointerDeviceKind, kPrimaryMouseButton;
import 'package:flutter/services.dart' show MethodCall, MethodChannel;

import '../core/app_state.dart';
import '../core/backend.dart' show ChatPreview;
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'chat_page.dart' show ChatPage;
import 'common.dart';
import 'wide.dart';

/// One chat open in its own window.
class ChatWindowInfo {
  const ChatWindowInfo(this.view, this.roomId, this.title);

  /// The window's Flutter view.
  final int view;
  final String roomId;
  final String title;
}

class ChatWindows {
  ChatWindows._();

  static const _ch = MethodChannel('app.burumy/windows');

  /// The Windows PC app only (phones and the web preview have one screen).
  static bool supported = !kIsWeb && Platform.isWindows;

  /// The size a new window opens at (Telegram Desktop's chat window is
  /// about this; the person can resize it).
  static const width = 480, height = 720;

  /// The open windows, by view.
  static final windows = ValueNotifier<Map<int, ChatWindowInfo>>(const {});

  /// The window the person last clicked or brought to the front (0 = the
  /// main window).
  static int activeView = 0;

  /// True while the person works in a chat window: pages and menus opened
  /// there stay in that window (not in the main window's right pane).
  static bool get inChatWindow => activeView != 0 && windows.value.containsKey(activeView);

  /// Makes what a chat window shows (set by the app, see main.dart).
  static Widget Function(ChatWindowInfo w)? builder;

  static ChatWindowInfo? ofRoom(String roomId) {
    for (final w in windows.value.values) {
      if (w.roomId == roomId) return w;
    }
    return null;
  }

  static bool isOpen(String roomId) => ofRoom(roomId) != null;

  static bool _listening = false;
  static void listen() {
    if (_listening || !supported) return;
    _listening = true;
    _ch.setMethodCallHandler(handle);
  }

  /// Messages from Windows: a window was closed or came to the front.
  @visibleForTesting
  static Future<void> handle(MethodCall call) async {
    final id = (call.arguments as num?)?.toInt();
    if (id == null) return;
    switch (call.method) {
      case 'closed':
        if (!windows.value.containsKey(id)) return;
        windows.value = {...windows.value}..remove(id);
        if (activeView == id) activeView = 0;
      case 'activated':
        activeView = id;
    }
  }

  /// Opens [roomId] in a window of its own, or brings its window to the
  /// front when it already has one. [atCursor]: where the mouse is (a chat
  /// dragged out of the list).
  static Future<void> open(String roomId, String title, {bool atCursor = false}) async {
    if (!supported) return;
    listen();
    final have = ofRoom(roomId);
    if (have != null) {
      await _ch.invokeMethod<bool>('focus', {'view': have.view});
      return;
    }
    // The chat leaves the main window's right pane (one chat, one place).
    if (Wide.selected.value == roomId) {
      Wide.detail.currentState?.popUntil((r) => r.isFirst);
      Wide.selected.value = null;
    }
    final id = await _ch.invokeMethod<int>('open', {
      'engine': PlatformDispatcher.instance.engineId,
      'title': title,
      'width': width,
      'height': height,
      'atCursor': atCursor,
    });
    if (id == null) return;
    windows.value = {...windows.value, id: ChatWindowInfo(id, roomId, title)};
    activeView = id;
  }

  /// Brings the window of [roomId] to the front (false: it has none).
  static Future<bool> focus(String roomId) async {
    final w = ofRoom(roomId);
    if (w == null) return false;
    await _ch.invokeMethod<bool>('focus', {'view': w.view});
    return true;
  }

  static Future<void> close(int view) async {
    if (!windows.value.containsKey(view)) return;
    windows.value = {...windows.value}..remove(view);
    if (activeView == view) activeView = 0;
    if (supported) await _ch.invokeMethod<void>('close', {'view': view});
  }

  static Future<void> closeAll() async {
    for (final v in windows.value.keys.toList()) {
      await close(v);
    }
  }

  static AppState? _bound;

  /// The account on screen. The windows close when it locks, logs out or
  /// another account is switched to: what they showed must not stay
  /// visible (app lock, hide password, panic).
  static void bind(AppState s) {
    if (identical(_bound, s)) return;
    _bound?.removeListener(_check);
    if (_bound != null) unawaited(closeAll());
    _bound = s;
    s.addListener(_check);
  }

  static void _check() {
    final s = _bound;
    if (s == null || windows.value.isEmpty) return;
    if (s.locked || !s.loggedIn) unawaited(closeAll());
  }
}

/// Starts the app: with room for chat windows on the PC, as before
/// elsewhere.
void runBurumy(Widget app) {
  if (!ChatWindows.supported) return runApp(app);
  ChatWindows.listen();
  runWidget(ChatWindowsRoot(app: app));
}

/// All windows of the app: the main one and one per open chat window.
class ChatWindowsRoot extends StatefulWidget {
  const ChatWindowsRoot({super.key, required this.app});
  final Widget app;

  @override
  State<ChatWindowsRoot> createState() => _ChatWindowsRootState();
}

class _ChatWindowsRootState extends State<ChatWindowsRoot> with WidgetsBindingObserver {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    ChatWindows.windows.addListener(changed);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    ChatWindows.windows.removeListener(changed);
    super.dispose();
  }

  void changed() => setState(() {});

  // A window (a Flutter view) came or went.
  @override
  void didChangeMetrics() => setState(() {});

  @override
  Widget build(BuildContext context) {
    final pd = WidgetsBinding.instance.platformDispatcher;
    final main = pd.implicitView!;
    final open = ChatWindows.windows.value;
    final make = ChatWindows.builder;
    return ViewCollection(
      views: [
        View(view: main, child: _Touch(view: 0, child: widget.app)),
        for (final FlutterView v in pd.views)
          if (v.viewId != main.viewId && open[v.viewId] != null && make != null)
            View(
              key: ValueKey('chat-window-${v.viewId}'),
              view: v,
              child: _Touch(
                view: v.viewId,
                child: ChatWindowScope(info: open[v.viewId]!, child: make(open[v.viewId]!)),
              ),
            ),
      ],
    );
  }
}

/// Notes which window the person is using.
class _Touch extends StatelessWidget {
  const _Touch({required this.view, required this.child});
  final int view;
  final Widget child;

  @override
  Widget build(BuildContext context) => Listener(
    behavior: HitTestBehavior.translucent,
    onPointerDown: (_) => ChatWindows.activeView = view,
    child: child,
  );
}

/// Marks everything inside a chat window.
class ChatWindowScope extends InheritedWidget {
  const ChatWindowScope({super.key, required this.info, required super.child});
  final ChatWindowInfo info;

  static ChatWindowInfo? of(BuildContext context) => context.getInheritedWidgetOfExactType<ChatWindowScope>()?.info;

  /// The chat a window opened with: it has nothing to go back to, so no
  /// back button (Telegram Desktop's chat window has none either).
  static bool isRoot(BuildContext context) => of(context) != null && !(ModalRoute.of(context)?.canPop ?? false);

  @override
  bool updateShouldNotify(ChatWindowScope old) => old.info != info;
}

/// What a chat window shows: the chat, nothing around it.
class ChatWindowHome extends StatelessWidget {
  const ChatWindowHome({super.key, required this.info});
  final ChatWindowInfo info;

  @override
  Widget build(BuildContext context) => ChatPage(key: ValueKey('window-chat-${info.roomId}'), roomId: info.roomId, title: info.title);
}

/// A chat row that can be dragged out of the window with the left mouse
/// button: let go outside the window and the chat opens in a new window
/// right there. A small card with the chat's photo and name follows the
/// mouse while it is inside the window.
class DragOut extends StatefulWidget {
  const DragOut({super.key, required this.chat, required this.child});
  final ChatPreview chat;
  final Widget child;

  /// How far the mouse moves before the drag starts (a click that wobbles
  /// a little stays a click).
  static const start = 10.0;

  @override
  State<DragOut> createState() => _DragOutState();
}

class _DragOutState extends State<DragOut> {
  Offset? down;
  bool dragging = false;
  OverlayEntry? entry;
  final at = ValueNotifier<(Offset, bool)>((Offset.zero, false));

  @override
  void dispose() {
    drop();
    at.dispose();
    super.dispose();
  }

  bool outside(Offset p) {
    final v = View.of(context);
    final size = v.physicalSize / v.devicePixelRatio;
    return !(Offset.zero & size).contains(p);
  }

  void begin() {
    dragging = true;
    entry = OverlayEntry(
      builder: (_) => ValueListenableBuilder<(Offset, bool)>(
        valueListenable: at,
        builder: (c, v, _) => _Ghost(chat: widget.chat, at: v.$1, out: v.$2),
      ),
    );
    Overlay.of(context, rootOverlay: true).insert(entry!);
  }

  void drop() {
    entry?.remove();
    entry = null;
    dragging = false;
    down = null;
  }

  @override
  Widget build(BuildContext context) {
    if (!ChatWindows.supported) return widget.child;
    return Listener(
      onPointerDown: (e) {
        if (e.kind == PointerDeviceKind.mouse && e.buttons == kPrimaryMouseButton) down = e.position;
      },
      onPointerMove: (e) {
        final d = down;
        if (d == null) return;
        if (!dragging && (e.position - d).distance > DragOut.start) begin();
        if (dragging) at.value = (e.position, outside(e.position));
      },
      onPointerUp: (e) {
        final out = dragging && outside(e.position);
        drop();
        if (out) unawaited(ChatWindows.open(widget.chat.roomId, widget.chat.name, atCursor: true));
      },
      onPointerCancel: (_) => drop(),
      child: widget.child,
    );
  }
}

/// The card under the mouse while a chat is dragged. Past the window's
/// edge it waits at the edge and says that letting go opens a window.
class _Ghost extends StatelessWidget {
  const _Ghost({required this.chat, required this.at, required this.out});
  final ChatPreview chat;
  final Offset at;
  final bool out;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    final l = L.of(context);
    final size = MediaQuery.sizeOf(context);
    const w = 260.0, h = 64.0;
    final x = (at.dx - 24).clamp(0.0, size.width - w);
    final y = (at.dy - h / 2).clamp(0.0, size.height - h);
    return Positioned(
      left: x,
      top: y,
      child: IgnorePointer(
        child: Container(
          key: const Key('drag-out-card'),
          width: w,
          height: h,
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[2]),
          decoration: BoxDecoration(
            color: p.background.withValues(alpha: 0.94),
            borderRadius: BorderRadius.circular(Tokens.radius[3]),
            boxShadow: const [BoxShadow(color: Color(0x33000000), blurRadius: 18, offset: Offset(0, 6))],
          ),
          child: Row(
            children: [
              Avatar(name: chat.name, size: 40, squircle: !chat.isDirect, userId: chat.isDirect ? chat.peer : null, roomId: chat.roomId),
              SizedBox(width: Tokens.space[2]),
              Expanded(
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      chat.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Tokens.body.style.copyWith(color: p.label, fontWeight: FontWeight.w500),
                    ),
                    Text(
                      out ? l.dragOutLetGo : l.dragOutHint,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Tokens.caption.style.copyWith(color: out ? p.accent : p.secondaryLabel),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
