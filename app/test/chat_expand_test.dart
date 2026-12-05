// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 대화 펼치기 (Eric 2026-12-04): long press → "펼치기" turns the row into a
// small chat card in place; several stay in list order; "위로 모으기"
// gathers them at the top where three fill the screen exactly; "제자리로"
// puts them back; sending from a card lands in the chat; ⌃ folds one,
// "돌아가기" folds all; a sixth folds the oldest.
import 'dart:io';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/core/features.dart';
import 'package:burumy/demo/sample.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/chat_expand.dart';
import 'package:burumy/ui/chat_list_page.dart' show ChatRowTile;
import 'package:burumy/ui/glass.dart' show FloatingTabBar, GlassTopBar;
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('chat expand: open in place, gather three to fill, back in place, send, fold', (t) async {
    Features.chatExpand = true;
    addTearDown(() => Features.chatExpand = false);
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

    Finder row(String name) => find.descendant(of: find.byType(ChatRowTile), matching: find.text(name));
    String id(String name) => s.chats.firstWhere((c) => c.name == name).roomId;
    List<String> order() => [for (final e in t.widgetList<ChatRowTile>(find.byType(ChatRowTile, skipOffstage: false))) e.chat.roomId];
    Future<void> expand(String name) async {
      await t.scrollUntilVisible(row(name), 200, scrollable: find.byType(Scrollable).first);
      await t.longPress(row(name));
      await t.pumpAndSettle();
      expect(find.byKey(const Key('menu-expand')), findsOneWidget);
      await t.tap(find.byKey(const Key('menu-expand')));
      await t.pumpAndSettle();
    }

    final names = [for (final c in s.chats.where((c) => !c.archived && c.roomId != s.savedRoomId).take(8)) c.name];
    final before = order();
    final first = names[0], second = names[2], third = names[4];
    await expand(first);
    final a = id(first);
    expect(find.byKey(Key('expand-card-$a')), findsOneWidget);
    expect(find.byKey(const Key('expand-bar')), findsOneWidget);
    // The row became the card: it is no longer drawn as a plain row.
    expect(order().contains(a), isFalse);

    await expand(second);
    await expand(third);
    expect(ChatExpand.open(s), [a, id(second), id(third)]);

    // Rows around them keep their order.
    final rest = before.where((x) => !ChatExpand.open(s).contains(x)).toList();
    expect(order().where(rest.contains).toList(), rest.where(order().contains).toList());

    // 위로 모으기: the three come first and fill the space between the top
    // bar and the bar over the tab bar exactly.
    await t.tap(find.byKey(const Key('expand-gather')));
    await t.pumpAndSettle();
    expect(find.text('제자리로'), findsOneWidget);
    final cards = [for (final x in ChatExpand.open(s)) t.getRect(find.byKey(Key('expand-card-$x')))];
    cards.sort((x, y) => x.top.compareTo(y.top));
    final ctx = t.element(find.byKey(const Key('expand-bar')));
    // (The page's inset already holds the top bar.)
    final top = MediaQuery.paddingOf(ctx).top;
    expect(top, GlassTopBar.height);
    final bottom = 852 - FloatingTabBar.room(ctx) - ChatExpand.barHeight - ChatExpand.gap;
    expect(cards.first.top, closeTo(top + ChatExpand.gap / 2, 1));
    expect(cards.last.bottom, closeTo(bottom - ChatExpand.gap / 2, 1));
    expect(cards[1].top - cards[0].bottom, closeTo(ChatExpand.gap, 0.5));
    // Messages run on under the see-through name bar (Eric 2026-12-05
    // "글씨 좀 보이게"): the list starts at the card's top, not below the bar.
    final x0 = ChatExpand.open(s).first;
    expect(t.getRect(find.byKey(Key('expand-list-$x0'))).top, closeTo(t.getRect(find.byKey(Key('expand-head-$x0'))).top, 0.5));
    expect(find.byKey(const Key('list-search')), findsNothing);

    // Send from a card: it lands in the chat.
    final c = id(third);
    await t.enterText(find.byKey(Key('expand-input-$c')), '펼친 칸에서 보냈어요');
    await t.tap(find.byKey(Key('expand-send-$c')));
    await t.pumpAndSettle();
    final tl = await s.backend.timeline(c, limit: 5);
    expect(tl.last.body, '펼친 칸에서 보냈어요');
    expect(tl.last.mine, isTrue);
    // Back in place: each open chat in the row it was opened at.
    await t.tap(find.byKey(const Key('expand-gather')));
    await t.pumpAndSettle();
    expect(find.text('위로 모으기'), findsOneWidget);
    final shown = ChatExpand.arrange(s, [
      for (final x in s.chats)
        if (!x.archived) x,
    ]).map((x) => x.roomId).toList();
    expect(shown.indexOf(a), lessThan(shown.indexOf(c)));

    // Keyboard stays up while the list is swiped (Eric 2026-12-04); a tap
    // outside still puts it away. (Desktop rules here: Flutter drops focus
    // on any touch outside, like phone web.)
    await t.ensureVisible(find.byKey(Key('expand-input-$c')));
    await t.pumpAndSettle();
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    await t.tap(find.byKey(Key('expand-input-$c')));
    await t.pump();
    final field = find.descendant(of: find.byKey(Key('expand-input-$c')), matching: find.byType(EditableText));
    bool focused() => t.widget<EditableText>(field).focusNode.hasFocus;
    expect(focused(), isTrue);
    await t.drag(find.byKey(Key('expand-card-$c')), const Offset(0, -120));
    await t.pumpAndSettle();
    expect(focused(), isTrue);
    await t.drag(find.byKey(Key('expand-card-$c')), const Offset(0, 120));
    await t.pumpAndSettle();
    expect(focused(), isTrue);
    await t.tapAt(const Offset(200, 790));
    await t.pumpAndSettle();
    expect(focused(), isFalse);
    debugDefaultTargetPlatformOverride = null;

    // ⌃ folds one; 돌아가기 folds all and the bar goes.
    await t.ensureVisible(find.byKey(Key('expand-close-$a')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(Key('expand-close-$a')));
    await t.pumpAndSettle();
    expect(ChatExpand.open(s), [id(second), id(third)]);
    await t.tap(find.byKey(const Key('expand-back')));
    await t.pumpAndSettle();
    expect(ChatExpand.open(s), isEmpty);
    expect(find.byKey(const Key('expand-bar')), findsNothing);
  });

  test('five open at most', () {
    expect(ChatExpand.max, 5);
  });
}
