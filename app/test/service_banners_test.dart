// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 운영자 정지 안내 + 전체 공지 (admin page, 2026-12-04): a paused account
// sees a row on top of the chat list that opens the reason and 이의신청;
// the operator's notice shows for everyone and can be closed.
import 'dart:io';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/core/backend.dart';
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
    await loadFont('Pretendard', ['assets/fonts/Pretendard-Regular.otf', 'assets/fonts/Pretendard-Medium.otf', 'assets/fonts/Pretendard-SemiBold.otf']);
    await loadFont('PhosphorRegular', ['assets/fonts/Phosphor-Regular.ttf']);
    await loadFont('PhosphorFill', ['assets/fonts/Phosphor-Fill.ttf']);
  });

  testWidgets('paused by the operator: row on top, reason in their words, appeal; notice closes', (t) async {
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    final b = FakeBackend()
      ..paused = Suspension(suspended: true, until: DateTime(2027, 1, 3), reason: '스팸 신고 5건')
      ..notice = const ServiceNotice(text: '오늘 밤 2시~3시 서버 점검이 있어요', maintenance: true);
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    await b.createGroup('동네 러닝 크루', ['@sujin:test']);
    await s.refresh();
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('paused-banner')), findsOneWidget);
    expect(find.text('계정이 정지됐어요'), findsOneWidget);
    expect(find.text('오늘 밤 2시~3시 서버 점검이 있어요'), findsOneWidget);
    expect(find.text('점검 안내'), findsOneWidget);
    await expectLater(find.byType(BurumyApp), matchesGoldenFile('shots/ko_service_banners.png'));

    await t.tap(find.byKey(const Key('service-notice-close')));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('service-notice')), findsNothing, reason: 'closed until the words change');

    await t.tap(find.byKey(const Key('paused-banner')));
    await t.pumpAndSettle();
    expect(find.textContaining('이유: 스팸 신고 5건'), findsOneWidget);
    await t.enterText(find.byKey(const Key('appeal-field')), '동창 모임 공지를 보낸 거예요');
    await t.pump();
    await t.tap(find.byKey(const Key('appeal-send')));
    await t.pumpAndSettle();
    expect(b.appeals, ['동창 모임 공지를 보낸 거예요']);
    expect(find.byKey(const Key('appeal-note')), findsOneWidget);
    s.stopLive();
  });

  testWidgets('operator answered: shortened shows their answer', (t) async {
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    final b = FakeBackend()
      ..paused = Suspension(suspended: true, until: DateTime(2027, 1, 3), reason: '스팸', appeal: 'shortened', answer: '처음이니까 3일로 줄였어요');
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    await s.refresh();
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('service-notice')), findsNothing);
    await t.tap(find.byKey(const Key('paused-banner')));
    await t.pumpAndSettle();
    expect(find.textContaining('운영팀이 정지 기간을 줄였어요.'), findsOneWidget);
    expect(find.textContaining('운영팀 답: 처음이니까 3일로 줄였어요'), findsOneWidget);
    s.stopLive();
  });
}
