// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Every attach-sheet tab (Eric 2026-12-02 "아래 목록 다 해 봐"): it opens, its
// close button is the same round ✕, and the ✕ closes the sheet.
import 'package:burumy/core/app_state.dart';
import 'package:burumy/main.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart' show Scrollable;
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';

void main() {
  for (final group in [true, false]) {
    testWidgets('every attach tab closes with the same ✕ (${group ? 'group' : '1:1'})', (t) async {
      t.view.physicalSize = const Size(393 * 3, 852 * 3);
      t.view.devicePixelRatio = 3;
      addTearDown(t.view.reset);
      final fake = FakeBackend();
      final state = AppState(fake, locale: const Locale('ko'));
      await fake.login(id: 'me', password: 'x');
      if (group) {
        await fake.createGroup('우리 팀', ['@mina:test']);
      } else {
        await fake.createDirectChat('@bob:test');
      }
      await state.refresh();
      await t.pumpWidget(BurumyApp(state: state));
      await t.pumpAndSettle();
      await t.tap((group ? find.text('우리 팀') : find.textContaining('bob')).first);
      await t.pumpAndSettle();

      Future<void> settle() async {
        for (var i = 0; i < 15; i++) {
          await t.pump(const Duration(milliseconds: 100));
        }
      }

      final ids = group
          ? ['videonote', 'poll', 'checklist', 'lottery', 'form', 'faq', 'guide', 'links', 'templates', 'audio', 'rich', 'meetup', 'checkin', 'flow', 'location', 'contact']
          : ['videonote', 'poll', 'checklist', 'links', 'templates', 'audio', 'rich', 'meetup', 'location', 'contact', 'bubble'];
      final report = <String>[];
      for (final id in ids) {
        if (id == 'gallery' || id == 'file' || id == 'scan') continue;
        if (find.byKey(const Key('attach-tabbar')).evaluate().isEmpty) {
          await t.tap(find.byKey(const Key('attach')));
          await settle();
        }
        final bar = find
            .descendant(of: find.byKey(const Key('attach-sheet')), matching: find.byWidgetPredicate((w) => w is Scrollable && w.axisDirection == AxisDirection.right))
            .last;
        await t.dragUntilVisible(find.byKey(Key('attach-tab-$id')), bar, const Offset(-120, 0));
        await settle();
        await t.tap(find.byKey(Key('attach-tab-$id')));
        await settle();
        final inSheet = find.byKey(const Key('attach-tabbar')).evaluate().isNotEmpty;
        final x = [const Key('video-note-close'), const Key('article-close'), const Key('bubble-close'), const Key('back')].map(find.byKey).firstWhere((f) => f.evaluate().isNotEmpty, orElse: () => find.text('취소'));
        final how = x.evaluate().isEmpty ? 'none' : (x.toString().contains('취소') ? '취소' : 'x');
        if (x.evaluate().isNotEmpty) {
          await t.tap(x.last);
          await settle();
        }
        final closed = find.byKey(const Key('attach-tabbar')).evaluate().isEmpty;
        // Pages pushed over the chat ("templates", "audio") close back to the chat.
        final back = find.byKey(const Key('attach')).evaluate().isNotEmpty;
        // ignore: avoid_print
        print('TAB $id: ${inSheet ? 'in sheet' : 'own page'}, close=$how, closed=${closed && back}');
        report.add('$id: ${inSheet ? 'in sheet' : 'own page'}, close=$how, closed=${closed && back}');
        // Whatever is left open, go back to the chat.
        for (var n = 0; n < 4 && (find.byKey(const Key('attach')).evaluate().isEmpty || find.byKey(const Key('attach-tabbar')).evaluate().isNotEmpty); n++) {
          final b = find.byKey(const Key('back'));
          if (b.evaluate().isEmpty) break;
          await t.tap(b.last, warnIfMissed: false);
          await settle();
        }
      }
      // ignore: avoid_print
      print(report.join('\n'));
      expect(report.where((r) => !r.endsWith('close=x, closed=true')), isEmpty);
    });
  }
}
