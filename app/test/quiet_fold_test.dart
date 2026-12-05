// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 조용한 목록 (Eric 2026-12-04): chosen chats fold into one row at the
// bottom of the chat list; by kind (muted / groups / channels) and one by
// one; always or by time and day; tap shows them, long press rests it;
// the long-press menu puts a chat in or out.
import 'dart:async';
import 'dart:io';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/core/features.dart';
import 'package:burumy/core/quiet_fold.dart';
import 'package:burumy/demo/sample.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/chat_list_page.dart' show ChatRowTile;
import 'package:burumy/ui/quiet_fold_ui.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('time window: crosses midnight, belongs to the day it started', () {
    // 2026-11-23 is a Monday.
    bool at(DateTime t, {String days = '1234567'}) => QuietFold.inWindowOf('time', 21 * 60, 8 * 60, days, t);
    expect(at(DateTime(2026, 11, 23, 20, 59)), isFalse);
    expect(at(DateTime(2026, 11, 23, 21)), isTrue);
    expect(at(DateTime(2026, 11, 24, 7, 59)), isTrue);
    expect(at(DateTime(2026, 11, 24, 8)), isFalse);
    // Only Monday ticked: Monday night yes, Tuesday early morning still
    // Monday's window, Tuesday night no.
    expect(at(DateTime(2026, 11, 23, 23), days: '1'), isTrue);
    expect(at(DateTime(2026, 11, 24, 6), days: '1'), isTrue);
    expect(at(DateTime(2026, 11, 24, 22), days: '1'), isFalse);
    expect(QuietFold.inWindowOf('always', 0, 0, '', DateTime(2026, 11, 24, 12)), isTrue);
    // Same-day window.
    expect(QuietFold.inWindowOf('time', 9 * 60, 18 * 60, '1234567', DateTime(2026, 11, 24, 12)), isTrue);
    expect(QuietFold.inWindowOf('time', 9 * 60, 18 * 60, '1234567', DateTime(2026, 11, 24, 19)), isFalse);
  });

  testWidgets('quiet list: kinds fold into one row, tap shows, hold rests, menu adds', (t) async {
    Features.quietFold = true;
    addTearDown(() => Features.quietFold = false);
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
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

    final listedChats = s.chats.where((c) => !c.archived && c.roomId != s.savedRoomId && !s.isRequest(c.roomId)).toList();
    final channels = listedChats.where((c) => c.isChannel && !c.pinned).toList();
    final person = listedChats.firstWhere((c) => c.isDirect && !c.pinned && !c.muted);
    expect(channels, isNotEmpty);
    List<String> rows() => [for (final e in t.widgetList<ChatRowTile>(find.byType(ChatRowTile, skipOffstage: false))) e.chat.roomId];
    final rowFinder = find.byKey(const Key('quiet-fold-row'), skipOffstage: false);

    // Off: nothing folds.
    expect(rowFinder, findsNothing);

    // On with only channels.
    await s.setOn(QuietFold.mutedKey, false);
    await s.setOn(QuietFold.onKey, true);
    await t.pumpAndSettle();
    expect(rowFinder, findsOneWidget);
    expect(find.text('나중에 볼 대화 ${channels.length}개', skipOffstage: false), findsOneWidget);
    for (final c in channels) {
      expect(rows().contains(c.roomId), isFalse, reason: c.name);
    }
    expect(rows().contains(person.roomId), isTrue);
    // The row is the last thing in the list.
    final quiet = t.getRect(rowFinder);
    for (final e in t.widgetList<ChatRowTile>(find.byType(ChatRowTile, skipOffstage: false))) {
      expect(t.getRect(find.byWidget(e, skipOffstage: false)).top, lessThan(quiet.top));
    }

    // Tap: the folded chats show under the row.
    await t.scrollUntilVisible(find.byKey(const Key('quiet-fold-row')), 300, scrollable: find.byType(Scrollable).first);
    await t.tap(find.byKey(const Key('quiet-fold-row')));
    await t.pumpAndSettle();
    expect(rows().contains(channels.first.roomId), isTrue);
    await t.tap(find.byKey(const Key('quiet-fold-row')));
    await t.pumpAndSettle();
    expect(rows().contains(channels.first.roomId), isFalse);

    // Long press: rests (chats back in place), tap the resting row folds again.
    await t.scrollUntilVisible(find.byKey(const Key('quiet-fold-row')), 300, scrollable: find.byType(Scrollable).first);
    await t.longPress(find.byKey(const Key('quiet-fold-row')));
    await t.pumpAndSettle();
    expect(QuietFold.paused(s, b.clock), isTrue);
    expect(rows().contains(channels.first.roomId), isTrue);
    expect(find.byKey(const Key('quiet-fold-resting'), skipOffstage: false), findsOneWidget);
    await t.scrollUntilVisible(find.byKey(const Key('quiet-fold-resting')), 300, scrollable: find.byType(Scrollable).first);
    await t.tap(find.byKey(const Key('quiet-fold-resting')));
    await t.pump(const Duration(seconds: 3));
    await t.pumpAndSettle();
    expect(QuietFold.paused(s, b.clock), isFalse);
    expect(rows().contains(channels.first.roomId), isFalse);

    // One by one: the person goes in, one channel is kept out.
    await QuietFold.setRoom(s, person, true);
    await QuietFold.setRoom(s, channels.first, false);
    await t.pumpAndSettle();
    expect(rows().contains(person.roomId), isFalse);
    expect(rows().contains(channels.first.roomId), isTrue);
    await QuietFold.setRoom(s, person, false);
    await QuietFold.setRoom(s, channels.first, true);
    expect(QuietFold.rooms(s), isEmpty);
    expect(QuietFold.kept(s), isEmpty);

    // Long-press menu on a chat row: "조용한 목록에 넣기".
    await t.scrollUntilVisible(
      find.descendant(of: find.byType(ChatRowTile), matching: find.text(person.name)),
      -300,
      scrollable: find.byType(Scrollable).first,
    );
    await t.longPress(find.descendant(of: find.byType(ChatRowTile), matching: find.text(person.name)));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('menu-quiet')));
    await t.pump(const Duration(seconds: 3));
    await t.pumpAndSettle();
    expect(QuietFold.covers(s, person), isTrue);
    expect(rows().contains(person.roomId), isFalse);

    // By time: outside 21:00–08:00 nothing folds (the demo clock says 20:00).
    await s.setPref(QuietFold.modeKey, 'time');
    await t.pumpAndSettle();
    expect(rowFinder, findsNothing);
    b.now = DateTime(2026, 11, 23, 21, 30);
    await s.setPref(QuietFold.fromKey, '${21 * 60}');
    await t.pumpAndSettle();
    expect(rowFinder, findsOneWidget);
    expect(find.textContaining('08:00까지', skipOffstage: false), findsOneWidget);
  });

  testWidgets('quiet list settings page: switch, time, days, kinds, pick', (t) async {
    Features.quietFold = true;
    addTearDown(() => Features.quietFold = false);
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    final b = demoSample(true, File('test/assets/sample_photo.png').readAsBytesSync());
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    s.settings = await b.settings();
    await s.refresh();
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    final nav = t.state<NavigatorState>(find.byType(Navigator).first);
    unawaited(nav.push(CupertinoPageRoute<void>(builder: (_) => const QuietFoldPage())));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('quiet-fold-always')), findsNothing);
    await t.tap(find.byKey(const Key('pref-quiet_fold')));
    await t.pumpAndSettle();
    expect(QuietFold.on(s), isTrue);
    await t.tap(find.byKey(const Key('quiet-fold-time')));
    await t.pumpAndSettle();
    expect(QuietFold.mode(s), 'time');
    expect(find.text('21:00'), findsOneWidget);
    expect(find.text('08:00'), findsOneWidget);
    await t.tap(find.byKey(const Key('quiet-fold-day-7')));
    await t.pumpAndSettle();
    expect(QuietFold.days(s), '123456');
    await t.scrollUntilVisible(
      find.byKey(const Key('quiet-fold-pick-row')),
      200,
      scrollable: find.descendant(of: find.byType(QuietFoldPage), matching: find.byType(Scrollable)).first,
    );
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('quiet-fold-pick-row')));
    await t.pumpAndSettle();
    final c = s.chats.firstWhere((c) => c.isDirect && !c.archived && !c.pinned && !c.muted && c.roomId != s.savedRoomId && !s.isRequest(c.roomId));
    await t.scrollUntilVisible(
      find.byKey(Key('quiet-fold-pick-${c.roomId}')),
      200,
      scrollable: find.descendant(of: find.byType(QuietFoldPickPage), matching: find.byType(Scrollable)).first,
    );
    await t.pumpAndSettle();
    await t.tap(find.byKey(Key('quiet-fold-pick-${c.roomId}')));
    await t.pumpAndSettle();
    expect(QuietFold.rooms(s), {c.roomId});
    expect(find.text('직접 넣었어요'), findsOneWidget);
  });
}
