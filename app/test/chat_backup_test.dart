// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 대화 백업 (우리 서버, 암호화): off at first; turning it on needs the
// 대화 복구 키 (else the reason shows under the switch); on shows the last
// backup and "지금 백업하기".
import 'package:burumy/core/app_state.dart';
import 'package:burumy/l10n/app_localizations.dart';
import 'package:burumy/ui/chat_backup_page.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';

void main() {
  testWidgets('chat backup: off first, needs a key, then on', (t) async {
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    final b = FakeBackend();
    await b.login(id: 'me', password: 'x');
    final s = AppState(b, locale: const Locale('ko'));
    await t.pumpWidget(AppScope(
      state: s,
      child: CupertinoApp(
        locale: const Locale('ko'),
        localizationsDelegates: const [L.delegate, GlobalMaterialLocalizations.delegate, GlobalWidgetsLocalizations.delegate, GlobalCupertinoLocalizations.delegate],
        supportedLocales: L.supportedLocales,
        home: const ChatBackupPage(),
      ),
    ));
    await t.pumpAndSettle();
    expect(find.textContaining('iCloud'), findsOneWidget);
    expect(find.textContaining('꺼져 있어요'), findsOneWidget);
    expect(find.byKey(const Key('chat-backup-now')), findsNothing);

    // No recovery key yet: stays off and says why.
    await t.tap(find.byKey(const Key('chat-backup-toggle')));
    await t.pumpAndSettle();
    expect(find.textContaining('먼저 대화 복구 키'), findsOneWidget);
    expect(b.history[0], 0);

    b.recovery = true;
    await t.tap(find.byKey(const Key('chat-backup-toggle')));
    await t.pumpAndSettle();
    expect(b.history[0], 1);
    expect(find.byKey(const Key('chat-backup-last')), findsOneWidget);
    expect(find.textContaining('사라지는 메시지'), findsOneWidget);
    await t.tap(find.byKey(const Key('chat-backup-now')));
    await t.pumpAndSettle();

    // Off again.
    await t.tap(find.byKey(const Key('chat-backup-toggle')));
    await t.pumpAndSettle();
    expect(b.history[0], 0);
  });
}
