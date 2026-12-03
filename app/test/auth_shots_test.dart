// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 가입 · 로그인 · 앱 잠금 in the glass look (Eric 2026-12-02, mockup 1):
// screenshots of every screen, green and blue themes.
import 'dart:io';

import 'package:burumy/brand/brand.dart';
import 'package:burumy/core/app_state.dart';
import 'package:burumy/main.dart';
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
    await loadFont('Pretendard', ['assets/fonts/Pretendard-Regular.otf', 'assets/fonts/Pretendard-Medium.otf', 'assets/fonts/Pretendard-SemiBold.otf', 'assets/fonts/Pretendard-Bold.otf']);
    final home = Platform.environment['HOME'];
    await loadFont('packages/cupertino_icons/CupertinoIcons', ['$home/.pub-cache/hosted/pub.dev/cupertino_icons-1.0.9/assets/CupertinoIcons.ttf']);
  });

  Future<void> phone(WidgetTester t) async {
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
  }

  Future<void> shot(WidgetTester t, String name) => expectLater(find.byType(CupertinoApp), matchesGoldenFile('shots/$name.png'));

  for (final f in [BrandFamily.green, BrandFamily.blue]) {
    testWidgets('shots: sign-up, password, log-in, lock (${f.name})', (t) async {
      await phone(t);
      final fake = FakeBackend();
      final s = AppState(fake, family: f, locale: const Locale('ko'));
      await t.pumpWidget(BurumyApp(state: s));
      await t.pumpAndSettle();
      await t.enterText(find.byKey(const Key('auth-id')), 'eric.kim');
      await t.enterText(find.byKey(const Key('auth-name')), '에릭');
      await t.pumpAndSettle(const Duration(seconds: 1));
      await shot(t, 'ko_40_signup_${f.name}');
      await t.tap(find.byKey(const Key('auth-next')));
      await t.pumpAndSettle();
      await t.enterText(find.byKey(const Key('auth-pw')), 'abcd1234!');
      await t.enterText(find.byKey(const Key('auth-pw2')), 'abcd1234!');
      await t.pumpAndSettle();
      await shot(t, 'ko_41_password_${f.name}');
      await t.tap(find.byKey(const Key('auth-back')));
      await t.pumpAndSettle();
      await t.tap(find.byKey(const Key('auth-switch')));
      await t.pumpAndSettle();
      await shot(t, 'ko_42_login_${f.name}');

      // App lock, after one wrong try.
      await fake.login(id: 'me', password: 'x');
      fake.normalPw = 'normal123';
      await s.refresh();
      await s.checkLock();
      await t.pumpAndSettle();
      await t.enterText(find.byKey(const Key('lock-password')), 'wrong-one1');
      await t.tap(find.byKey(const Key('lock-open')));
      await t.pumpAndSettle();
      expect(find.byKey(const Key('lock-wrong')), findsOneWidget);
      await shot(t, 'ko_43_lock_${f.name}');
    });
  }
}
