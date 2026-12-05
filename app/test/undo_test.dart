// 되돌리기 (Eric 2026-12-04 "실수해도 괜찮게"): one black capsule, 5 seconds
// for every regrettable action; nothing reaches the server before the time
// is up, and leaving the app does what was waiting at once.
import 'package:burumy/core/app_state.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/chat_row_actions.dart';
import 'package:burumy/ui/undo.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';

void main() {
  Future<(FakeBackend, AppState, String)> app(WidgetTester t) async {
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    final b = FakeBackend();
    await b.login(id: 'me', password: 'demo');
    final s = AppState(b, locale: const Locale('ko'));
    final room = await b.createDirectChat('@bob:test');
    await s.refresh();
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    return (b, s, room);
  }

  BuildContext ctx(WidgetTester t, String room) => t.element(find.byKey(ValueKey('swipe-$room')));

  testWidgets('later: nothing before 5 s, then it runs; 되돌리기 stops it', (t) async {
    final (_, _, room) = await app(t);
    var ran = 0;
    Undo.later(ctx(t, room), (n) => '$n초 뒤 지워요', () async => ran++);
    await t.pump();
    expect(find.text('5초 뒤 지워요'), findsOneWidget);
    await t.pump(const Duration(seconds: 3));
    expect(find.text('2초 뒤 지워요'), findsOneWidget);
    expect(ran, 0);
    await t.pump(const Duration(seconds: 2));
    await t.pump();
    expect(ran, 1);
    expect(find.byKey(const Key('undo-countdown')), findsNothing);

    var undone = false;
    Undo.later(ctx(t, room), (n) => '$n', () async => ran++, onUndo: () => undone = true);
    await t.pump();
    await t.tap(find.byKey(const Key('undo-countdown-undo')));
    await t.pump(const Duration(seconds: 6));
    expect(undone, isTrue);
    expect(ran, 1);
  });

  testWidgets('a newer capsule does the older one now; leaving the app does all', (t) async {
    final (_, _, room) = await app(t);
    final ran = <String>[];
    Undo.later(ctx(t, room), (n) => 'a$n', () async => ran.add('a'));
    await t.pump();
    Undo.later(ctx(t, room), (n) => 'b$n', () async => ran.add('b'));
    await t.pump();
    expect(ran, ['a']);
    expect(find.text('b5'), findsOneWidget);
    expect(find.text('a5'), findsNothing);
    await Undo.flushAll();
    await t.pump();
    expect(ran, ['a', 'b']);
    expect(find.byKey(const Key('undo-countdown')), findsNothing);
    // Nothing runs twice when the time would have been up.
    await t.pump(const Duration(seconds: 6));
    expect(ran, ['a', 'b']);
  });

  testWidgets('archive and mute: done at once, no capsule (Eric: only for delete/leave)', (t) async {
    final (_, s, room) = await app(t);
    await runChatAction(ctx(t, room), s.chats.firstWhere((c) => c.roomId == room), 'mute');
    await t.pumpAndSettle();
    expect(s.chats.firstWhere((c) => c.roomId == room).muted, isTrue);
    expect(find.byKey(const Key('undo-countdown')), findsNothing);
    await runChatAction(ctx(t, room), s.chats.firstWhere((c) => c.roomId == room), 'archive');
    await t.pumpAndSettle();
    expect(s.chats.firstWhere((c) => c.roomId == room).archived, isTrue);
    expect(find.byKey(const Key('undo-countdown')), findsNothing);
    await t.pump(const Duration(seconds: 6));
  });

  testWidgets('delete chat: hidden at once, left only after 5 s or when the app goes away', (t) async {
    final (b, s, room) = await app(t);
    final chat = s.chats.firstWhere((c) => c.roomId == room);
    await runChatAction(ctx(t, room), chat, 'delete');
    await t.pump();
    expect(find.byKey(ValueKey('swipe-$room')), findsNothing);
    expect(find.text('5초 뒤 삭제돼요'), findsOneWidget);
    await t.tap(find.byKey(const Key('undo-countdown-undo')));
    await t.pumpAndSettle();
    expect(find.byKey(ValueKey('swipe-$room')), findsOneWidget);
    expect(s.chats.any((c) => c.roomId == room), isTrue);

    // Again, and the app is closed before the 5 seconds end.
    await runChatAction(ctx(t, room), s.chats.firstWhere((c) => c.roomId == room), 'delete');
    await t.pump();
    await Undo.flushAll();
    await t.pumpAndSettle();
    expect(s.chats.any((c) => c.roomId == room), isFalse);
    expect(PendingDelete.has(room), isFalse);
    expect(b.loggedIn, isTrue);
  });
}
