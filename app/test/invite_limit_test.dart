// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 하루 초대 200명: when today's invites are used up (new engine: no invite
// pass left; v2 server: "too many invites today"), the person is told why.
import 'package:burumy/l10n/app_localizations.dart';
import 'package:burumy/ui/room_rules_pages.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final why in ['Exception: invites used up today', 'M_FORBIDDEN burumy: too many invites today']) {
    testWidgets('invite limit is explained: $why', (t) async {
      bool? shown;
      await t.pumpWidget(CupertinoApp(
        locale: const Locale('ko'),
        localizationsDelegates: const [L.delegate, GlobalMaterialLocalizations.delegate, GlobalWidgetsLocalizations.delegate, GlobalCupertinoLocalizations.delegate],
        supportedLocales: L.supportedLocales,
        home: Builder(builder: (c) => CupertinoButton(onPressed: () async => shown = await explainInviteLimit(c, StateError(why)), child: const Text('go'))),
      ));
      await t.tap(find.text('go'));
      await t.pumpAndSettle();
      expect(find.byKey(const Key('invites-used-up')), findsOneWidget);
      expect(find.textContaining('200명'), findsOneWidget);
      await t.tap(find.text('확인'));
      await t.pumpAndSettle();
      expect(shown, isTrue);
    });
  }
  testWidgets('other errors are not the invite limit', (t) async {
    bool? shown;
    await t.pumpWidget(CupertinoApp(
      locale: const Locale('ko'),
      localizationsDelegates: const [L.delegate, GlobalMaterialLocalizations.delegate, GlobalWidgetsLocalizations.delegate, GlobalCupertinoLocalizations.delegate],
      supportedLocales: L.supportedLocales,
      home: Builder(builder: (c) => CupertinoButton(onPressed: () async => shown = await explainInviteLimit(c, StateError('network')), child: const Text('go'))),
    ));
    await t.tap(find.text('go'));
    await t.pumpAndSettle();
    expect(shown, isFalse);
  });
}
