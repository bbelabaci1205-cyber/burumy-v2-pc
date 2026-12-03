// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Look-only demo: the real app screens with example chats and no server.
// Build with -t lib/demo_main.dart (web preview, demo APK). Nothing leaves
// the device. Opens on the example chats; after logging out, any ID and
// password sign in again.
import 'dart:convert';
import 'dart:async';
import 'dart:ui';

import 'package:flutter/widgets.dart';

import 'core/licenses.dart';
import 'core/app_state.dart';
import 'core/call_media.dart';
import 'demo/demo_call_media.dart';
import 'core/desktop_update.dart';
import 'demo/profile_sample.dart';
import 'core/accounts.dart';
import 'demo/demo_backend.dart';
import 'demo/group16_sample.dart';
import 'demo/import_sample.dart';
import 'demo/world.dart';
import 'demo/storage_sample.dart' show demoWorkAccount;
import 'main.dart' show AccountsHost;
import 'ui/chat_windows.dart' show runBurumy;

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final ko = PlatformDispatcher.instance.locale.languageCode != 'en';
  final (:b, :photo) = await demoWorld(ko);
  // Several accounts work in the preview too: a work account with chats
  // (hold it in Settings to peek, tip 178); a third one starts empty.
  final work = demoWorkAccount(ko);
  await work.login(id: 'burumy_work', password: 'demo');
  final book = MemoryBookStore()
    ..json = jsonEncode({
      'accounts': [
        {'slot': 0, 'user': '@me:test'},
        {'slot': 1, 'user': '@burumy_work:test'},
      ],
      'active': 0,
    });
  final accounts = Accounts(
    store: book,
    openSlot: (slot) async => slot == 0 ? b : (slot == 1 ? work : FakeBackend(lock: b.lk)),
    eraseSlot: (_) async {},
    makeState: AppState.new,
    onShown: (s) async {
      if (s.backend.loggedIn) await s.afterLogin();
    },
  );
  final state = await accounts.load();
  await state.login('me', 'demo');
  // Web preview starts quiet (Eric 2026-11-28: demo messages went "띠링" on
  // open in a quiet place). 설정 > 알림 > 앱 안 소리 turns it back on.
  if (state.settings['in_app_sound'] == null) await state.setOn('in_app_sound', false);
  // The sample import goes in as me (after logging in).
  await addImportSample(b, ko, photo);
  // 사진 제안 card (tip 373) as the newest message in Mina's chat.
  await addProfileSuggestCard(b);
  wireGroup16Spam(b, state, ko);
  // No call server in the preview: calls ring, nobody answers, and the
  // 메시지 남기기 buttons show (엄마 doesn't pick up after 6 seconds).
  CallMedia.make = DemoCallMedia.new;
  registerExtraLicenses();
  runBurumy(AccountsHost(accounts: accounts));
  unawaited(checkDesktopUpdate());
  // Example files that take long to make (drawn photos, GIFs, tunes) are
  // made right after the first screen shows, so the preview opens faster.
  unawaited(() async {
    await WidgetsBinding.instance.waitUntilFirstFrameRasterized;
    await b.runLater();
    for (final e in Map.of(b.prefs).entries) {
      if (state.settings[e.key] == null) await state.setPref(e.key, e.value);
    }
  }());
}
