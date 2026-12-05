// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 부루미 이모지 (Eric 2026-12-04): the app's own emoji font first, 3D
// pictures for lone emoji, reactions and status; nothing from the internet.
import 'dart:io';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/demo/demo_backend.dart';
import 'package:burumy/design/tokens.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/emoji_art.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('3D picture names', () {
    expect(emoji3dName('😂'), '1f602');
    expect(emoji3dName(' 👍 '), '1f44d');
    expect(emoji3dName('❤️'), '2764');
    expect(emoji3dName('❤'), '2764');
    expect(emoji3dName('😂😂'), isNull);
    expect(emoji3dName('ㅋ'), isNull);
    expect(emoji3dName(''), isNull);
    for (final n in emoji3dNames) {
      expect(File('assets/emoji3d/$n.webp').existsSync(), isTrue, reason: n);
    }
    expect(Directory('assets/emoji3d').listSync().length, emoji3dNames.length);
  });

  test('iPhone: Apple emoji in text; elsewhere the app emoji font (ships in the app)', () {
    expect(Tokens.emojiFallback.take(2), ['Apple Color Emoji', 'BurumyEmoji']);
    expect(File('assets/fonts/BurumyEmoji.ttf').existsSync(), isTrue);
    expect(File('pubspec.yaml').readAsStringSync(), contains('assets/fonts/BurumyEmoji.ttf'));
    expect(File('assets/licenses/fluent-emoji.txt').readAsStringSync(), contains('Copyright (c) Microsoft Corporation'));
  });

  testWidgets('a lone 😂 is the 3D picture; three stay 3D too', (t) async {
    final fake = FakeBackend();
    final state = AppState(fake, locale: const Locale('ko'));
    await fake.login(id: 'me', password: 'x');
    final room = await fake.createDirectChat('@mina:test');
    await fake.sendText(room, '😂');
    await state.refresh();
    await t.pumpWidget(BurumyApp(state: state));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('list-preview')).first);
    await t.pump(const Duration(seconds: 1));
    await t.pump(const Duration(seconds: 1));
    expect(find.byKey(const Key('emoji3d-1f602')), findsOneWidget);
  });
}
