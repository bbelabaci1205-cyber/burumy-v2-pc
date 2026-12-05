// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Test build: the real app screens on the NEW engine (MLS) with our delivery
// server running inside this page (server address "local", bridge feature
// `mls-local`). Nothing goes over the network: sign up with any ID, and
// the people of the v2 preview's chats live in the same page and send
// them (demo/mls_world.dart), and answer when written to. Every
// message still goes the real way: sealed by MLS, through the server code,
// opened on the other side. The page keeps the whole small world, so a
// reload keeps the chats. Build with -t lib/mls_main.dart. Never a release.
import 'dart:async';
import 'dart:convert';
import 'dart:math' show Random;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/widgets.dart';
import 'package:path_provider/path_provider.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'core/safety.dart' show burumyKeychain;

import 'core/accounts.dart';
import 'core/ai_local.dart';
import 'core/app_state.dart';
import 'core/backend.dart' show Msg;
import 'core/call_media.dart';
import 'core/features.dart';
import 'core/translate.dart';
import 'demo/demo_ai.dart';
import 'demo/demo_call_media.dart';
import 'demo/mls_world.dart';
import 'demo/world.dart';
import 'demo/import_sample.dart' show addImportSample;
import 'demo/profile_sample.dart' show addProfileSuggestCard;
import 'src/rust/api/device.dart' show localWorld, localNewPhoneQr, localNewPhoneFinish;
import 'ui/link_pc.dart' show PcLinkCode;
import 'demo/translate_sample.dart' show DemoTranslate;
import 'ui/app_icon.dart';
import 'ui/look_studio.dart' show RoomLookLevels;
import 'core/licenses.dart';
import 'core/rust_backend.dart';
import 'main.dart' show AccountsHost;
import 'src/rust/frb_generated.dart';

/// Which delivery server: "local" (inside this page) or a real one given at
/// build time with --dart-define=BURUMY_SERVER=https://… (shared test server,
/// so two people on two phones can talk).
const _server = String.fromEnvironment('BURUMY_SERVER', defaultValue: 'local');
bool get _local => _server == 'local';

/// Kept apart from every other build on the same site.
final _p = _local ? 'burumy.mlslocal8.' : 'burumy.mlsreal.';
const _s = FlutterSecureStorage(iOptions: burumyKeychain);

class _Kept implements SessionStore, LockStore {
  _Kept(this.k);
  final String k;
  @override
  Future<String?> read() => _s.read(key: _p + k);
  @override
  Future<void> write(String? json) => json == null ? _s.delete(key: _p + k) : _s.write(key: _p + k, value: json);
}

class _Book implements AccountBookStore {
  @override
  Future<String?> read() => _s.read(key: '${_p}accounts');
  @override
  Future<void> write(String json) => _s.write(key: '${_p}accounts', value: json);
}

Future<RustBackend> _open(int slot) async {
  var pass = await _s.read(key: '${_p}store.$slot');
  if (pass == null) {
    final rnd = Random.secure();
    pass = base64UrlEncode(List<int>.generate(32, (_) => rnd.nextInt(256)));
    await _s.write(key: '${_p}store.$slot', value: pass);
  }
  final name = _local ? 'burumy-mls-local8-$slot' : 'burumy-mls-real-$slot';
  return RustBackend.open(
    server: _server,
    // In a browser the name is enough; the PC app keeps it in its own app
    // folder (never wherever it happened to be started from).
    dataDir: kIsWeb ? name : '${(await getApplicationSupportDirectory()).path}/$name',
    storePassphrase: pass,
    store: _Kept('session.$slot'),
    lock: _Kept('lock'),
  );
}

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  // Everything the v2 preview shows is on here too (real builds turn
  // these on one by one at release).
  Features.feed = true;
  Features.joinGate = true;
  Features.chatSafety = true;
  Features.loginSafety = true;
  Features.tipsD1 = true;
  Features.search = true;
  Features.tipsReply = true;
  Features.shareLinks = true;
  Features.tipsLink = true;
  Features.tipsAiRead = true;
  Features.tipsAudio = true;
  Features.funFx = true;
  Features.chatImport = true;
  Features.photoSend = true;
  Features.profile = true;
  Features.emojiStickers = true;
  Features.channelTips = true;
  Features.ownWay = true;
  Features.chatTables = true;
  Features.chatExpand = true;
  Features.quietFold = true;
  RoomLookLevels.on = false;
  AppIconPicker.preview = true;
  // No phone AI, translator or call server in a browser test: the
  // preview's stand-ins (calls ring, nobody answers).
  LocalAi.engine = DemoAi();
  unawaited(LocalAi.status());
  Translate.engine = DemoTranslate();
  CallMedia.make = DemoCallMedia.new;
  final accounts = Accounts(
    store: _Book(),
    openSlot: _open,
    eraseSlot: (slot) async {
      await _s.delete(key: '${_p}session.$slot');
      await _s.delete(key: '${_p}store.$slot');
    },
    makeState: AppState.new,
    onShown: (s) async {
      if (s.backend.loggedIn) await s.afterLogin();
    },
    // A hidden account's slot is in no plain list: never hand it out again.
    slotUsed: (slot) async => await _s.read(key: '${_p}store.$slot') != null,
  );
  // The in-page test world: a quiet close (account password) runs in
  // seconds instead of days, so it can be watched.
  Accounts.quietFast = _local;
  final state = await accounts.load();
  await state.checkLock();
  if (state.backend.loggedIn && !state.locked) await state.afterLogin();
  registerExtraLicenses();
  runApp(AccountsHost(accounts: accounts));
  // The people living in the page bring the whole v2 preview's chats
  // (sent for real, a few per sync, after sign-up). Made right after the
  // first screen shows (about 3 s of work); the engine's world waits for it.
  if (_local) {
    await WidgetsBinding.instance.waitUntilFirstFrameRasterized;
    final (:b, :photo) = await demoWorld(true);
    await b.runLater(); // every example file made before the script is written
    // The v2 preview's last samples: the KakaoTalk import in 김민지's chat
    // and her 사진 제안 card (the newest message there).
    // The samples are sent as me (as in the v2 preview after logging in).
    if (!b.loggedIn) await b.login(id: 'me', password: 'demo');
    final before = {for (final m in b.rooms['!r0'] ?? const <Msg>[]) m.id};
    await addImportSample(b, true, photo);
    await addProfileSuggestCard(b);
    final late = {for (final m in b.rooms['!r0'] ?? const <Msg>[]) m.id}.difference(before);
    final w = mlsWorldScript(b, photo: photo, late: late);
    await localWorld(script: w.json, media: w.media);
    // 설정 > 기기 > QR로 기기 연결: a pretend new phone to try it with.
    PcLinkCode.previewNewPhoneQr = localNewPhoneQr;
    PcLinkCode.previewNewPhoneFinish = localNewPhoneFinish;
    // The preview's folders and topic-tab places, once the chats are in.
    final prefs = MlsDemoPrefs(mlsDemoPrefs(b));
    var busy = false;
    Timer.periodic(const Duration(seconds: 5), (_) async {
      if (busy) return;
      busy = true;
      try {
        await prefs.apply(accounts.state);
      } catch (_) {
      } finally {
        busy = false;
      }
    });
  }
}
