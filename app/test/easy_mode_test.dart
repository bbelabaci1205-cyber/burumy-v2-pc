// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 큰 글씨 모드 (Eric 2026-12-05, for parents): one switch in 설정 > 모양
// makes text, buttons and icons bigger and greys darker, app-wide.
import 'dart:io';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/demo/demo_backend.dart';
import 'package:burumy/demo/sample.dart';
import 'package:burumy/design/tokens.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/easy_zoom.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

FakeBackend sample() => demoSample(true, File('test/assets/sample_photo.png').readAsBytesSync());

Future<AppState> start(WidgetTester t, {bool easy = false, String? text}) async {
  t.view.physicalSize = const Size(393 * 3, 852 * 3);
  t.view.devicePixelRatio = 3;
  addTearDown(t.view.reset);
  final b = sample();
  final s = AppState(b, locale: const Locale('ko'));
  await b.login(id: 'me', password: 'x');
  await s.refresh();
  if (easy) await s.setOn(Easy.pref, true);
  if (text != null) await s.setPref(Easy.textPref, text);
  await t.pumpWidget(BurumyApp(state: s));
  await t.pumpAndSettle();
  return s;
}

Future<void> settle(WidgetTester t) async {
  for (var i = 0; i < 12; i++) {
    await t.pump(const Duration(milliseconds: 100));
  }
}

void main() {
  tearDown(() => Palette.strong = false);

  testWidgets("search '부모님' finds 큰 글씨 모드; switching it on makes the app bigger", (t) async {
    final s = await start(t);
    expect(find.byType(EasyZoom), findsOneWidget);
    double width() => MediaQuery.sizeOf(t.element(find.byKey(const Key('tab-chats')))).width;
    expect(width(), 393);
    await t.tap(find.byKey(const Key('tab-settings')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('settings-search')));
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('settings-search-field')), '부모님 글씨');
    await t.pumpAndSettle();
    final hit = find.byKey(const Key('settings-hit-0'));
    expect(find.descendant(of: hit, matching: find.textContaining('큰 글씨 모드', findRichText: true)), findsOneWidget);
    expect(find.descendant(of: hit, matching: find.text('꺼짐')), findsOneWidget);
    await t.tap(hit);
    await t.pump();
    await settle(t);
    final sw = find.byKey(const Key('pref-easy_mode'));
    expect(sw, findsOneWidget);
    expect(find.text('글씨, 버튼, 아이콘이 모두 커지고 글자가 더 진해져요'), findsOneWidget);
    await t.pumpAndSettle();

    await t.tap(sw);
    await t.pumpAndSettle();
    expect(s.easy, isTrue);
    expect(s.textScale, Easy.textStart);
    expect(Palette.strong, isTrue);
    // The app now lays out on a narrower screen that is drawn bigger.
    expect(width(), closeTo(393 / Easy.zoom, 0.5));
    // The text slider moves to its own bigger range; the normal size is kept.
    expect(find.byKey(const Key('text-size')), findsOneWidget);
    expect(t.widget<CupertinoSlider>(find.byKey(const Key('text-size'))).min, Easy.textMin);

    await t.tap(sw);
    await t.pumpAndSettle();
    expect(s.easy, isFalse);
    expect(s.textScale, 1.0);
    expect(width(), 393);
    expect(Palette.strong, isFalse);
  });

  testWidgets('a tap still lands on the button that is drawn there', (t) async {
    await start(t, easy: true);
    // tab bar buttons are drawn bigger and still answer where they show
    await t.tap(find.byKey(const Key('tab-settings')));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('settings-search')), findsOneWidget);
    await t.tap(find.byKey(const Key('tab-chats')));
    await t.pumpAndSettle();
  });

  for (final text in [null, '1.50']) {
    testWidgets('main screens fit with no overflow at ${text ?? '130 %'} text', (t) async {
      await start(t, easy: true, text: text);
      for (final tab in ['tab-contacts', 'tab-calls', 'tab-settings', 'tab-chats']) {
        await t.tap(find.byKey(Key(tab)));
        await t.pumpAndSettle();
      }
      await t.tap(find.byKey(const Key('list-preview')).first);
      await t.pumpAndSettle();
      expect(find.byType(EditableText), findsWidgets);
    });
  }
}
