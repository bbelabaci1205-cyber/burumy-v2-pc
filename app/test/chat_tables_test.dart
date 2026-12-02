// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 대화 테이블 (Eric 2026-11-28, stage 1): long press → "대화 테이블에
// 올리기" puts the chat on a table over the list (top half, the list below
// it); a second fills the space above the tab bar; sending from a table
// lands in the chat; a third replaces the oldest; X takes it off.
import 'dart:io';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/core/features.dart';
import 'package:burumy/demo/sample.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/chat_folders.dart' show FolderTabsHeader;
import 'package:burumy/ui/chat_list_page.dart' show ChatRowTile;
import 'package:burumy/ui/chat_tables.dart';
import 'package:burumy/ui/glass.dart' show GlassTopBar;
import 'package:burumy/ui/profile_page.dart' show ChatInfoPage;
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('chat tables: put on, two stacked, send, third replaces oldest, close', (t) async {
    Features.chatTables = true;
    addTearDown(() => Features.chatTables = false);
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    addTearDown(t.view.resetViewInsets);
    final b = demoSample(true, File('test/assets/sample_photo.png').readAsBytesSync());
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    s.settings = await b.settings();
    await s.refresh();
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    await t.tap(find.text('대화').last);
    await t.pumpAndSettle();

    Finder row(String name) => find.descendant(of: find.byType(ChatRowTile), matching: find.text(name));
    Future<void> putOn(String name) async {
      await t.longPress(row(name));
      await t.pumpAndSettle();
      expect(find.byKey(const Key('menu-table')), findsOneWidget);
      expect(find.text('새로'), findsOneWidget);
      await t.tap(find.byKey(const Key('menu-table')));
      await t.pumpAndSettle();
    }

    String id(String name) => s.chats.firstWhere((c) => c.name == name).roomId;

    await putOn('김민지');
    final a = id('김민지');
    final one = t.getRect(find.byKey(Key('table-$a')));
    // Top half: under the status bar, as tall as one of two.
    expect(one.top, closeTo(ChatTables.gap + 0, 60));
    expect(one.left, ChatTables.gap);
    expect(one.width, 393 - ChatTables.gap * 2);
    // The list goes on under it.
    expect(find.text('가족'), findsWidgets);

    await putOn('가족');
    final f = id('가족');
    final top = t.getRect(find.byKey(Key('table-$a')));
    final low = t.getRect(find.byKey(Key('table-$f')));
    expect(top.height, closeTo(low.height, 0.5));
    expect(low.top - top.bottom, closeTo(ChatTables.gap, 0.5));
    expect(ChatTables.saved(s), [a, f]);

    // Keyboard up (iPhone Korean keyboard 336 pt): both tables shrink to
    // sit above it, the tab bar hides, the other table steps back.
    await t.tap(find.byKey(Key('table-input-$f')));
    t.view.viewInsets = const FakeViewPadding(bottom: 336 * 3);
    await t.pumpAndSettle();
    final kTop = t.getRect(find.byKey(Key('table-$a')));
    final kLow = t.getRect(find.byKey(Key('table-$f')));
    expect(kLow.bottom, closeTo(852 - 336 - ChatTables.gap, 0.5));
    expect(kLow.top - kTop.bottom, closeTo(ChatTables.gap, 0.5));
    expect(kTop.height, closeTo(kLow.height, 0.5));
    expect(kTop.height, lessThan(top.height));
    final bar = find.ancestor(of: find.byKey(const Key('tab-chats')), matching: find.byType(AnimatedOpacity)).first;
    expect(t.widget<AnimatedOpacity>(bar).opacity, 0);
    expect(t.widget<AnimatedOpacity>(find.byKey(Key('table-dim-$a'))).opacity, 1);
    expect(t.widget<AnimatedOpacity>(find.byKey(Key('table-dim-$f'))).opacity, 0);
    // Keyboard down: back to full size, tab bar back.
    t.view.viewInsets = FakeViewPadding.zero;
    await t.pumpAndSettle();
    expect(t.getRect(find.byKey(Key('table-$f'))), low);
    expect(t.widget<AnimatedOpacity>(bar).opacity, 1);

    // Back from another app the iPhone may report a too-big top inset: the
    // tables stay just under the status bar.
    t.view.padding = const FakeViewPadding(top: 117 * 3);
    await t.pumpAndSettle();
    expect(t.getRect(find.byKey(Key('table-$a'))).top, ChatTables.maxStatusBar + ChatTables.gap);
    t.view.resetPadding();
    await t.pumpAndSettle();

    // Write and send from the lower table: it lands in that chat.
    await t.enterText(find.byKey(Key('table-input-$f')), '테이블에서 보내요');
    await t.tap(find.byKey(Key('table-send-$f')));
    await t.pumpAndSettle();
    final last = (await b.timeline(f, limit: 1)).last;
    expect(last.body, '테이블에서 보내요');
    expect(last.mine, isTrue);
    expect(find.descendant(of: find.byKey(Key('table-$f')), matching: find.textContaining('테이블에서 보내요', findRichText: true)), findsOneWidget);

    // The name opens the chat's info, ↖↘ the chat itself (not the same).
    await t.tap(find.byKey(Key('table-open-$f')));
    await t.pumpAndSettle();
    expect(find.byType(ChatInfoPage), findsOneWidget);
    Navigator.of(t.element(find.byType(ChatInfoPage))).pop();
    await t.pumpAndSettle();
    expect(find.byType(ChatInfoPage), findsNothing);

    // A third tucks the upper one (김민지) beside the upper table.
    final third = s.chats.firstWhere((c) => c.name == '박서준');
    await ChatTables.add(t.element(find.byType(ChatTablesLayer)), third);
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f, third.roomId]);
    expect(ChatTables.tuckedIn(s, 0), [a]);
    expect(find.byKey(Key('table-$a')), findsNothing);
    final tab = t.getRect(find.byKey(Key('tucked-tab-$a')));
    expect(tab.left, lessThan(0));
    expect(tab.right, closeTo(ChatTables.tabShow, 0.5));
    final upper = t.getRect(find.byKey(Key('table-$f')));
    expect(tab.top, greaterThan(upper.top));
    expect(tab.bottom, lessThan(upper.bottom));

    // Swipe the lower table left: it tucks beside the lower table... and
    // with one table left, all tabs line up beside it, inside its height.
    await t.drag(find.byKey(Key('table-list-${third.roomId}')), const Offset(-150, 0));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f]);
    expect(ChatTables.tuckedIn(s, 1), [third.roomId]);
    final only = t.getRect(find.byKey(Key('table-$f')));
    for (final id in [a, third.roomId]) {
      final r = t.getRect(find.byKey(Key('tucked-tab-$id')));
      expect(r.bottom, lessThanOrEqualTo(only.bottom));
    }
    // A short swipe springs back.
    await t.drag(find.byKey(Key('table-list-$f')), const Offset(-40, 0));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f]);
    // While the only table is being swiped away, the list rises into its
    // place (no empty white space behind it).
    final rowBefore = t.getRect(find.byType(ChatRowTile).first).top;
    final g = await t.startGesture(t.getCenter(find.byKey(Key('table-list-$f'))));
    await g.moveBy(const Offset(30, 0));
    await g.moveBy(const Offset(170, 0));
    await t.pump();
    expect(t.getRect(find.byType(ChatRowTile).first).top, lessThan(rowBefore - 50));
    await g.moveBy(const Offset(-200, 0));
    await g.up();
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f]);
    expect(t.getRect(find.byType(ChatRowTile).first).top, closeTo(rowBefore, 1));
    // Swiped right: the table closes, with 5 s to undo.
    final before = ChatTables.tuckedIds(s);
    await t.drag(find.byKey(Key('table-list-$f')), const Offset(150, 0));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), isEmpty);
    expect(find.text('가족 테이블을 닫았어요'), findsOneWidget);
    await t.tap(find.descendant(of: find.byKey(const Key('undo-countdown')), matching: find.text('되돌리기')));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f]);
    expect(ChatTables.tuckedIds(s), before);

    // Tap the lower one's tab: with one table open it comes back as the
    // second (lower) table.
    await t.tap(find.byKey(Key('tucked-tab-${third.roomId}')));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f, third.roomId]);
    expect(ChatTables.tuckedIds(s), [a]);

    // Pull 김민지's tab out over the LOWER table: it takes that place and
    // 박서준 tucks beside the lower table.
    final lowRect = t.getRect(find.byKey(Key('table-${third.roomId}')));
    final from = t.getCenter(find.byKey(Key('tucked-tab-$a')));
    await t.dragFrom(from, Offset(80, lowRect.center.dy - from.dy));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f, a]);
    expect(ChatTables.tuckedIn(s, 1), [third.roomId]);
    expect(t.getRect(find.byKey(Key('tucked-tab-${third.roomId}'))).top, greaterThan(t.getRect(find.byKey(Key('table-$a'))).top));
    // Drag 박서준's tab up (not out): it moves beside the upper table.
    final from2 = t.getCenter(find.byKey(Key('tucked-tab-${third.roomId}')));
    await t.dragFrom(from2, Offset(0, t.getRect(find.byKey(Key('table-$f'))).center.dy - from2.dy));
    await t.pumpAndSettle();
    expect(ChatTables.tuckedIn(s, 0), [third.roomId]);
    expect(ChatTables.saved(s), [f, a]);
    // Pull it out over the UPPER table: swaps with 가족.
    final from3 = t.getCenter(find.byKey(Key('tucked-tab-${third.roomId}')));
    await t.dragFrom(from3, Offset(80, t.getRect(find.byKey(Key('table-$f'))).center.dy - from3.dy));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [third.roomId, a]);
    expect(ChatTables.tuckedIn(s, 0), [f]);

    // Putting more on tucks the upper table each time...
    final more = s.chats.where((c) => !{a, f, third.roomId}.contains(c.roomId) && c.roomId != s.savedRoomId).take(3).toList();
    for (final c in more) {
      await ChatTables.add(t.element(find.byType(ChatTablesLayer)), c);
      await t.pumpAndSettle();
    }
    // ...a full upper side hands the next one to the lower side: nothing lost.
    expect(ChatTables.tuckedIn(s, 0).length, ChatTables.maxTucked);
    expect(ChatTables.tuckedIn(s, 0).contains(f), isTrue);
    expect(ChatTables.tuckedIn(s, 1).length, 1);
    expect(find.textContaining('테이블을 내려놨어요'), findsNothing);
    await t.pump(const Duration(seconds: 4));
    await t.pumpAndSettle();

    // Both sides full (3 + 3): a drag never puts a chat away.
    // A full side (3) never pushes a chat out when dragging.
    final ids = s.chats.where((c) => c.roomId != s.savedRoomId).map((c) => c.roomId).take(6).toList();
    final (x, y) = (ids[0], ids[1]);
    final up = ids.sublist(2, 5);
    final down = ids[5];
    await s.setPref(ChatTables.pref, '$x,$y');
    await s.setPref(ChatTables.tuckedPref, [for (final i in up) '0:$i', '1:$down'].join(','));
    await t.pumpAndSettle();
    // The lower tab dropped on an upper one (straight up): they trade sides.
    final fromA = t.getCenter(find.byKey(Key('tucked-tab-$down')));
    final onB = t.getCenter(find.byKey(Key('tucked-tab-${up[1]}')));
    await t.dragFrom(fromA, Offset(0, onB.dy - fromA.dy));
    await t.pumpAndSettle();
    expect(ChatTables.tuckedIn(s, 0), [up[0], down, up[2]]);
    expect(ChatTables.tuckedIn(s, 1), [up[1]]);
    // A tab pulled onto the upper table (its side full): that table tucks
    // where the tab came from instead of pushing anyone out.
    final fromC = t.getCenter(find.byKey(Key('tucked-tab-${up[1]}')));
    final upY = t.getRect(find.byKey(Key('table-$x'))).center.dy;
    await t.dragFrom(fromC, Offset(80, upY - fromC.dy));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [up[1], y]);
    expect(ChatTables.tuckedIn(s, 0), [up[0], down, up[2]]);
    expect(ChatTables.tuckedIn(s, 1), [x]);
    // Upper side full but room below: a swipe left just tucks it there.
    await t.drag(find.byKey(Key('table-list-${up[1]}')), const Offset(-150, 0));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [y]);
    expect(ChatTables.tuckedIn(s, 1), [x, up[1]]);
    // Both sides full (3 + 3): it trades with a tab beside it instead (new
    // messages first, else the one tucked longest) - none lost.
    final every = s.chats.map((c) => c.roomId).toList();
    final rest6 = every.where((i) => i != y).toList();
    await s.setPref(ChatTables.tuckedPref, [for (final i in rest6.take(3)) '0:$i', for (final i in rest6.skip(3).take(3)) '1:$i'].join(','));
    await t.pumpAndSettle();
    await t.drag(find.byKey(Key('table-list-$y')), const Offset(-150, 0));
    await t.pumpAndSettle();
    final top0 = ChatTables.saved(s).first;
    expect(rest6.take(3), contains(top0));
    expect(ChatTables.tuckedIn(s, 0), contains(y));
    expect(ChatTables.tuckedIds(s).length, 6);
    await s.setPref(ChatTables.tuckedPref, '0:${rest6.last}');
    await s.setPref(ChatTables.pref, '$top0,$y');
    await t.pumpAndSettle();
    // The upper table dragged by its top bar over the lower one: they trade.
    final upperRect = t.getRect(find.byKey(Key('table-$top0')));
    await t.dragFrom(t.getCenter(find.byKey(Key('table-head-$top0'))), Offset(0, upperRect.height * 0.8));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [y, top0]);
    expect(t.getRect(find.byKey(Key('table-$top0'))).top, greaterThan(t.getRect(find.byKey(Key('table-$y'))).top));
    // No table open: the tabs stay under the folder bar.
    await ChatTables.remove(s, y);
    await ChatTables.remove(s, top0);
    await t.pumpAndSettle();
    // (Pinned folder bar: right under the top bar.)
    final folderBottom = GlassTopBar.height + FolderTabsHeader.extent;
    for (final id in ChatTables.tuckedIds(s)) {
      expect(t.getRect(find.byKey(Key('tucked-tab-$id'))).top, greaterThanOrEqualTo(folderBottom));
    }
    for (final id in [...ChatTables.tuckedIds(s), ...ChatTables.saved(s)]) {
      await ChatTables.remove(s, id);
    }
    await ChatTables.add(t.element(find.byType(ChatRowTile).first), s.chats.firstWhere((c) => c.roomId == f));
    await ChatTables.add(t.element(find.byType(ChatTablesLayer)), third);
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [f, third.roomId]);

    // X takes a table off; one left, the list shows again under it.
    await t.tap(find.byKey(Key('table-close-$f')));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), [third.roomId]);

    await t.tap(find.byKey(Key('table-close-${third.roomId}')));
    await t.pumpAndSettle();
    expect(find.byType(ChatTable), findsNothing);

    // Already on a table: the menu offers to take it off.
    await putOn('김민지');
    await t.longPress(row('김민지'));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('menu-table-off')), findsOneWidget);
    await t.tap(find.byKey(const Key('menu-table-off')));
    await t.pumpAndSettle();
    expect(ChatTables.saved(s), isEmpty);
    expect(find.byType(ChatTable), findsNothing);
  });
}
