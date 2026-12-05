// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 설정 검색 · 한 줄 설명 · 미리보기 · 5 묶음 (Eric 2026-12-05).
import 'dart:io';

import 'package:burumy/core/ai_local.dart';
import 'package:burumy/core/app_state.dart';
import 'package:burumy/demo/demo_ai.dart';
import 'package:burumy/demo/demo_backend.dart';
import 'package:burumy/demo/sample.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/settings_kit.dart';
import 'package:burumy/ui/settings_search.dart' show readSettingsAnswer;
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

FakeBackend sample() => demoSample(true, File('test/assets/sample_photo.png').readAsBytesSync());

Future<AppState> start(WidgetTester t) async {
  t.view.physicalSize = const Size(393 * 3, 852 * 3);
  t.view.devicePixelRatio = 3;
  addTearDown(t.view.reset);
  final b = sample();
  final s = AppState(b, locale: const Locale('ko'));
  await b.login(id: 'me', password: 'x');
  await s.refresh();
  await t.pumpWidget(BurumyApp(state: s));
  await t.pumpAndSettle();
  await t.tap(find.byKey(const Key('tab-settings')));
  await t.pumpAndSettle();
  return s;
}

Future<void> type(WidgetTester t, String q) async {
  await t.tap(find.byKey(const Key('settings-search')));
  await t.pumpAndSettle();
  await t.enterText(find.byKey(const Key('settings-search-field')), q);
  await t.pumpAndSettle();
}

/// Page slide-in + scroll, but not the whole 1.6 s flash.
Future<void> settle(WidgetTester t) async {
  for (var i = 0; i < 12; i++) {
    await t.pump(const Duration(milliseconds: 100));
  }
}

/// CupertinoSlider only takes a drag that starts on its knob.
Future<void> slide(WidgetTester t, String key, double at, double dx) async {
  final r = t.getRect(find.byKey(Key(key)));
  final x = r.left + 14 + (r.width - 28) * at;
  await t.dragFrom(Offset(x, r.center.dy), Offset(dx, 0));
}

class _Ai implements AiEngine {
  String? rules;
  @override
  Future<AiStatus> status() async => AiStatus.ready;
  @override
  Future<String> run({required String rules, required String text}) async {
    this.rules = rules;
    final line = rules.split('\n').firstWhere((x) => x.contains('야간 모드'));
    return '모양에서 야간 모드를 켜면 화면이 어두워져요.\nPICK: ${line.split('.').first}';
  }
}

void main() {
  testWidgets('settings has 5 titled groups', (t) async {
    await start(t);
    for (final h in ['내 것', '보안', '디자인', '도움']) {
      final f = find.text(h);
      await t.scrollUntilVisible(
        f,
        150,
        scrollable: find.descendant(of: find.byKey(const Key('settings-list')), matching: find.byType(Scrollable)).first,
      );
      expect(f, findsWidgets);
    }
    expect(find.text('연결된 기기', skipOffstage: false), findsOneWidget);
    expect(find.text('공식 배지 신청', skipOffstage: false), findsOneWidget);
    expect(find.byKey(const Key('share-in-demo')), findsNothing);
  });

  testWidgets("'글자' finds 텍스트 크기 with its path; tap scrolls to it and flashes", (t) async {
    await start(t);
    await type(t, '글자');
    expect(find.text('검색 결과 0개 · 누르면 바로 그 자리로 가요'), findsNothing);
    final first = find.byKey(const Key('settings-hit-0'));
    expect(find.descendant(of: first, matching: find.text('모양')), findsOneWidget);
    expect(find.descendant(of: first, matching: find.textContaining('텍스트 크기', findRichText: true)), findsOneWidget);
    await t.tap(first);
    await t.pump();
    await settle(t);
    expect(find.byKey(const Key('settings-jump-flash')), findsOneWidget);
    expect(find.byKey(const Key('text-size')), findsOneWidget);
    await t.pumpAndSettle();
    expect(find.byKey(const Key('settings-jump-flash')), findsNothing);
  });

  testWidgets('a row far down the page is built, scrolled to and flashed', (t) async {
    await start(t);
    await type(t, '에러');
    await t.tap(find.byKey(const Key('settings-hit-0')));
    await t.pump();
    await settle(t);
    final sw = find.byKey(const Key('pref-show_errors'));
    expect(sw, findsOneWidget);
    final y = t.getCenter(sw).dy;
    expect(y > 80 && y < 852, isTrue, reason: 'row on screen, y=$y');
    expect(find.byKey(const Key('settings-jump-flash')), findsOneWidget);
    await t.pumpAndSettle();
  });

  testWidgets('emergency password: found, but no on/off shown', (t) async {
    await start(t);
    await type(t, '비상');
    final hit = find.byKey(const Key('settings-hit-0'));
    expect(hit, findsOneWidget);
    expect(find.descendant(of: hit, matching: find.text('켜짐')), findsNothing);
    expect(find.descendant(of: hit, matching: find.text('꺼짐')), findsNothing);
  });

  testWidgets('nothing found says so; cancel goes back', (t) async {
    await start(t);
    await type(t, 'ㅋㅋㅋzz');
    expect(find.byKey(const Key('settings-search-none')), findsOneWidget);
    await t.tap(find.byKey(const Key('settings-search-cancel')));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('settings-search')), findsOneWidget);
  });

  testWidgets('preview card follows corners and text size at once', (t) async {
    final s = await start(t);
    await t.scrollUntilVisible(
      find.byKey(const Key('look-row')),
      150,
      scrollable: find.descendant(of: find.byKey(const Key('settings-list')), matching: find.byType(Scrollable)).first,
    );
    await t.drag(find.byKey(const Key('settings-list')), const Offset(0, -250));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('look-row')));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('look-preview')), findsOneWidget);
    double radius() {
      final c = t.widget<Container>(find.descendant(of: find.byKey(const Key('look-preview')), matching: find.byType(Container)).first);
      return ((c.decoration as BoxDecoration).borderRadius as BorderRadius).topLeft.x;
    }

    final before = radius();
    await slide(t, 'bubble-radius', (18 - 4) / 18, -400);
    await t.pumpAndSettle();
    expect(s.pref('bubble_radius', ''), '4');
    expect(radius(), lessThan(before));
    await slide(t, 'text-size', (1 - .85) / .45, 300);
    await t.pumpAndSettle();
    expect(double.parse(s.pref('text_size', '1')), greaterThan(1));
    expect(find.text('앱 전체 글자가 커지거나 작아져요'), findsOneWidget);
  });

  testWidgets('a question finds the setting (no AI): 글자 키우려면 어떻게 해?', (t) async {
    await start(t);
    await type(t, '글자 키우려면 어떻게 해?');
    expect(find.descendant(of: find.byKey(const Key('settings-hit-0')), matching: find.text('텍스트 크기')), findsOneWidget);
    await t.enterText(find.byKey(const Key('settings-search-field')), '밤에 화면이 너무 눈부셔요');
    await t.pumpAndSettle();
    expect(find.descendant(of: find.byKey(const Key('settings-hit-0')), matching: find.text('야간 모드')), findsOneWidget);
    await t.enterText(find.byKey(const Key('settings-search-field')), '모르는 사람 메시지 막고 싶어');
    await t.pumpAndSettle();
    expect(find.text('메시지 요청'), findsWidgets);
  });

  testWidgets('phone AI: asks with setting names only, answers and opens the pick', (t) async {
    final ai = _Ai();
    LocalAi.engine = ai;
    LocalAi.reset();
    addTearDown(() {
      LocalAi.engine = PhoneAi();
      LocalAi.reset();
    });
    await start(t);
    await type(t, '밤에 화면이 너무 눈부셔요');
    await t.tap(find.byKey(const Key('settings-ai-ask')));
    await t.pumpAndSettle();
    expect(find.text('모양에서 야간 모드를 켜면 화면이 어두워져요.'), findsOneWidget);
    expect(ai.rules, isNot(contains('@me')));
    await t.tap(find.byKey(const Key('settings-ai-go')));
    await t.pump();
    for (var i = 0; i < 12; i++) {
      await t.pump(const Duration(milliseconds: 100));
    }
    expect(find.byKey(const Key('night-switch')), findsOneWidget);
    await t.pumpAndSettle();
  });

  testWidgets('no phone AI (iPhone 14, web): no AI card', (t) async {
    await start(t);
    await type(t, '밤에 눈부셔');
    expect(find.byKey(const Key('settings-ai')), findsNothing);
  });

  test('AI reply: words and a pick inside the list only', () {
    expect(readSettingsAnswer('켜 보세요.\nPICK: 2', 5), ('켜 보세요.', 2));
    expect(readSettingsAnswer('잘 모르겠어요\nPICK: none', 5).$2, isNull);
    expect(readSettingsAnswer('PICK: 9', 5).$2, isNull);
  });

  test('web preview practice AI points at the top hit', () async {
    final out = await DemoAi(delay: Duration.zero).run(rules: 'You help people find settings in the app.\n0. 야간 모드 (설정 > 모양)\n1. 텍스트 크기 (설정 > 모양)\nPICK:', text: '밤에 눈부셔요');
    expect(readSettingsAnswer(out, 2).$2, 0);
    expect(out, contains('야간 모드'));
  });

  test('jump target is used once and only right after a tap', () {
    SettingsJump.to('x');
    expect(SettingsJump.take(), 'x');
    expect(SettingsJump.take(), isNull);
  });
}
