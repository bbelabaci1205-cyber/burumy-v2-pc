// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 탭 바꾸기 점 꼬리 (Eric 2026-12-04): the selected pill slides between
// tabs and leaves dots only while it moves; switched off the bar is the old
// one (a pill on each tab, no sliding layer).
import 'dart:io';

import 'package:burumy/brand/brand.dart';
import 'package:burumy/core/app_state.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/tab_trail.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';

Future<void> loadFont(String family, List<String> files) async {
  final l = FontLoader(family);
  for (final f in files) {
    l.addFont(Future.value(ByteData.sublistView(File(f).readAsBytesSync())));
  }
  await l.load();
}

void main() {
  setUpAll(() async {
    await loadFont('Pretendard', ['assets/fonts/Pretendard-Regular.otf', 'assets/fonts/Pretendard-Medium.otf', 'assets/fonts/Pretendard-SemiBold.otf']);
    await loadFont('PhosphorRegular', ['assets/fonts/Phosphor-Regular.ttf']);
    await loadFont('PhosphorFill', ['assets/fonts/Phosphor-Fill.ttf']);
  });

  Future<AppState> open(WidgetTester t, {BrandFamily family = BrandFamily.green}) async {
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    final b = FakeBackend();
    await b.login(id: 'me', password: 'demo');
    final s = AppState(b, family: family, locale: const Locale('ko'));
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    return s;
  }

  double pillX(WidgetTester t) => t.getRect(find.byKey(const Key('tab-pill'))).left;

  for (final f in [BrandFamily.green, BrandFamily.blue]) {
    testWidgets('pill slides and leaves dots only while moving (${f.name})', (t) async {
      await open(t, family: f);
      expect(TabTrail.on, isTrue, reason: 'on by default');
      final start = pillX(t);
      await t.tap(find.byKey(const Key('tab-contacts')));
      await t.pump();
      await t.pump(const Duration(milliseconds: 120));
      final mid = pillX(t);
      expect(mid, lessThan(start));
      expect(find.byKey(const Key('tab-trail-dots')), findsOneWidget);
      if (Platform.environment['TAB_TRAIL_SHOTS'] == '1') {
        await expectLater(find.byType(CupertinoApp), matchesGoldenFile('shots/ko_tab_trail_mid_${f.name}.png'));
      }
      await t.pumpAndSettle();
      expect(find.byKey(const Key('tab-trail-dots')), findsNothing, reason: 'dots gone when it stops');
      expect(pillX(t), lessThan(mid));
    });
  }

  testWidgets('switched off: old bar, no sliding pill', (t) async {
    final s = await open(t);
    await s.setOn(TabTrail.pref, false);
    await t.pumpAndSettle();
    expect(TabTrail.on, isFalse);
    expect(find.byType(SlidingTabPill), findsNothing);
    await t.tap(find.byKey(const Key('tab-contacts')));
    await t.pump(const Duration(milliseconds: 120));
    expect(find.byKey(const Key('tab-trail-dots')), findsNothing);
    await t.pumpAndSettle();
    await s.setOn(TabTrail.pref, true);
    await t.pumpAndSettle();
    expect(find.byType(SlidingTabPill), findsOneWidget, reason: 'turning it back on restores the trail');
  });
}
