// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 새 창에서 열기 (PC app, Eric 2026-12-03): right-click a chat > 새 창에서
// 열기, or drag a chat out of the window with the left mouse button. The
// Windows side is stood in for by a fake channel here.
import 'dart:io';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/demo/sample.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/chat_page.dart';
import 'package:burumy/ui/chat_windows.dart';
import 'package:burumy/ui/wide.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const ch = MethodChannel('app.burumy/windows');
  late List<MethodCall> calls;
  var nextView = 7;

  setUp(() {
    calls = [];
    ChatWindows.supported = true;
    ChatWindows.windows.value = const {};
    ChatWindows.activeView = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(ch, (c) async {
      calls.add(c);
      if (c.method == 'open') return nextView++;
      return null;
    });
  });

  tearDown(() {
    ChatWindows.supported = false;
    ChatWindows.windows.value = const {};
    ChatWindows.activeView = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(ch, null);
  });

  Future<AppState> pumpWide(WidgetTester t) async {
    t.view.physicalSize = const Size(1280, 800);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final b = demoSample(true, File('test/assets/sample_photo.png').readAsBytesSync());
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    s.settings = await b.settings();
    await s.refresh();
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    await t.tap(find.text('대화').last);
    await t.pumpAndSettle();
    return s;
  }

  testWidgets('right-click > 새 창에서 열기 opens the chat in its own window', (t) async {
    final s = await pumpWide(t);
    ChatWindows.bind(s);
    await t.tap(find.text('김민지').last, buttons: kSecondaryMouseButton, kind: PointerDeviceKind.mouse);
    await t.pumpAndSettle();
    // Telegram Desktop's first item.
    expect(find.text('새 창에서 열기'), findsOneWidget);
    await t.tap(find.text('새 창에서 열기'));
    await t.pumpAndSettle();
    final open = calls.where((c) => c.method == 'open').single;
    final args = open.arguments as Map;
    expect(args['title'], '김민지');
    expect(args['atCursor'], false);
    expect(args['width'], ChatWindows.width);
    final roomId = ChatWindows.windows.value.values.single.roomId;
    expect(ChatWindows.isOpen(roomId), isTrue);

    // Opening it again brings the same window to the front (no second one).
    await ChatWindows.open(roomId, '김민지');
    expect(calls.where((c) => c.method == 'open').length, 1);
    expect(calls.last.method, 'focus');

    // Clicking it in the list also goes to its window, not the right pane.
    ChatWindows.activeView = 0;
    await t.tap(find.text('김민지').last, kind: PointerDeviceKind.mouse);
    await t.pumpAndSettle();
    expect(calls.last.method, 'focus');
    expect(find.byType(ChatPage), findsNothing);

    // The person closes the window with its ✕.
    await ChatWindows.handle(const MethodCall('closed', 7));
    expect(ChatWindows.isOpen(roomId), isFalse);

    // A plain click opens a chat on the right as before.
    await t.tap(find.text('김민지').last, kind: PointerDeviceKind.mouse);
    await t.pumpAndSettle();
    expect(find.byType(ChatPage), findsOneWidget);
  });

  testWidgets('dragging a chat out of the window opens it where the mouse is', (t) async {
    await pumpWide(t);
    final row = t.getCenter(find.text('김민지').last);
    final g = await t.startGesture(row, kind: PointerDeviceKind.mouse, buttons: kPrimaryMouseButton);
    await g.moveBy(const Offset(40, 0));
    await t.pump();
    // The card follows the mouse inside the window.
    expect(find.byKey(const Key('drag-out-card')), findsOneWidget);
    expect(find.text('창 밖으로 끌어 놓으면 새 창으로 열려요'), findsOneWidget);
    // Let go inside the window: nothing opens.
    await g.up();
    await t.pumpAndSettle();
    expect(find.byKey(const Key('drag-out-card')), findsNothing);
    expect(calls.where((c) => c.method == 'open'), isEmpty);
    // The row did not slide open (the mouse doesn't swipe on the PC).
    expect(find.byKey(const Key('undo-countdown')), findsNothing);

    // Out past the right edge (Windows keeps the mouse with the app while
    // the button is down) and let go.
    final g2 = await t.startGesture(row, kind: PointerDeviceKind.mouse, buttons: kPrimaryMouseButton);
    await g2.moveTo(row + const Offset(30, 0));
    await t.pump();
    await g2.moveTo(const Offset(1400, 300));
    await t.pump();
    expect(find.text('놓으면 새 창으로 열려요'), findsOneWidget);
    await g2.up();
    await t.pumpAndSettle();
    final open = calls.where((c) => c.method == 'open').single;
    expect((open.arguments as Map)['atCursor'], true);
    expect((open.arguments as Map)['title'], '김민지');
    expect(find.byKey(const Key('drag-out-card')), findsNothing);
  });

  testWidgets('a chat window shows only its chat, with no back button', (t) async {
    t.view.physicalSize = const Size(480, 720);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final b = demoSample(true, File('test/assets/sample_photo.png').readAsBytesSync());
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    s.settings = await b.settings();
    await s.refresh();
    final room = s.chats.firstWhere((c) => c.name == '김민지');
    final info = ChatWindowInfo(9, room.roomId, room.name);
    ChatWindows.windows.value = {9: info};
    ChatWindows.activeView = 9;
    await t.pumpWidget(ChatWindowScope(info: info, child: BurumyApp(state: s, window: info)));
    await t.pumpAndSettle();
    expect(find.byType(ChatPage), findsOneWidget);
    expect(find.byKey(const Key('back')), findsNothing);
    expect(find.byKey(const Key('stories-bar')), findsNothing);
    // Pages opened here stay in this window.
    expect(Wide.on, isFalse);

    // Locking the app closes the windows (nothing stays on screen).
    ChatWindows.bind(s);
    s.locked = true;
    s.notifyListeners();
    await t.pump();
    expect(ChatWindows.windows.value, isEmpty);
    expect(calls.any((c) => c.method == 'close'), isTrue);
  });

  testWidgets('the PC app starts through the windows root', (t) async {
    t.view.physicalSize = const Size(1280, 800);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final b = demoSample(true, File('test/assets/sample_photo.png').readAsBytesSync());
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    s.settings = await b.settings();
    await s.refresh();
    // As runBurumy does on Windows: the root names its windows itself.
    await t.pumpWidget(ChatWindowsRoot(app: BurumyApp(state: s)), wrapWithView: false);
    await t.pumpAndSettle();
    expect(find.byKey(const Key('wide-empty')), findsOneWidget);
    // A window the app doesn't know yet (Windows told about it first) is
    // simply not drawn until it does.
    ChatWindows.windows.value = {42: const ChatWindowInfo(42, '!x', 'x')};
    await t.pump();
    expect(t.takeException(), isNull);
  });
}
