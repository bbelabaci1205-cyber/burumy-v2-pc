// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Several accounts on one phone (Telegram-style switch, Eric 2026-11-27):
// add / cancel / switch, the Settings-tab hold menu, the paid limit, and
// the fourth lock password that erases chosen accounts from this phone.
import 'package:burumy/core/accounts.dart';
import 'package:burumy/core/app_state.dart';
import 'package:burumy/core/draft_sync.dart';
import 'package:burumy/core/search.dart' show recentSearchPref;
import 'package:burumy/main.dart' show AccountsHost;
import 'package:burumy/ui/glass.dart' show GlassBack;

import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/cupertino.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';
import 'package:burumy/design/icons.dart';

Future<(Accounts, Map<int, FakeBackend>)> start(WidgetTester t) async {
  t.view.physicalSize = const Size(393 * 3, 852 * 3);
  t.view.devicePixelRatio = 3;
  addTearDown(t.view.reset);
  final lock = FakeLock();
  final made = <int, FakeBackend>{};
  final accounts = Accounts(
    store: MemoryBookStore(),
    openSlot: (slot) async => made[slot] ??= FakeBackend(lock: lock),
    eraseSlot: (slot) async => made.remove(slot),
    makeState: (b) => AppState(b, locale: const Locale('ko')),
    slotUsed: (slot) async => made.containsKey(slot),
  );
  final s = await accounts.load();
  await s.login('me', 'x');
  await made[0]!.createDirectChat('bob');
  await s.refresh();
  await t.pumpWidget(AccountsHost(accounts: accounts));
  await t.pumpAndSettle();
  return (accounts, made);
}

Future<void> tap(WidgetTester t, Finder f) async {
  await t.tap(f);
  await t.pumpAndSettle();
}

Future<void> openSettings(WidgetTester t) => tap(t, find.byKey(const Key('tab-settings')));

Future<void> addVia(WidgetTester t, String id) async {
  await openSettings(t);
  await tap(t, find.byKey(const Key('account-add')));
  // An empty sign-in page, with a way back.
  expect(find.byKey(const Key('auth-cancel-add')), findsOneWidget);
  await tap(t, find.text('이미 계정이 있어요'));
  await t.enterText(find.byKey(const Key('auth-id')), id);
  await t.enterText(find.byKey(const Key('auth-pw')), 'pass1234');
  await tap(t, find.byKey(const Key('auth-submit')));
}

Future<void> loadFont(String family, List<String> files) async {
  final l = FontLoader(family);
  for (final f in files) {
    l.addFont(Future.value(ByteData.sublistView(File(f).readAsBytesSync())));
  }
  await l.load();
}


/// Scrolls until [f] sits clear of the floating tab bar (Settings is in 5
/// titled groups since 2026-12-05, so rows sit lower than they used to).
Future<void> bringUp(WidgetTester t, Finder f, Finder scrollable) async {
  // Hold on to the list itself: `.last` may point elsewhere once it moves.
  final settings = find.descendant(of: find.byKey(const Key('settings-list')), matching: find.byType(Scrollable));
  final lists = settings.evaluate().isNotEmpty ? settings : scrollable;
  if (lists.evaluate().isEmpty) return;
  final list = lists.evaluate().first;
  final same = find.byElementPredicate((e) => identical(e, list));
  final bottom = t.getRect(same).bottom - 160;
  for (var i = 0; i < 40; i++) {
    if (f.evaluate().isNotEmpty) {
      if (find.ancestor(of: f.first, matching: find.byType(Scrollable)).evaluate().isEmpty) return;
      if (t.getCenter(f.first).dy < bottom) return;
    }
    await t.drag(same, const Offset(0, -150), warnIfMissed: false);
    await t.pumpAndSettle();
  }
}

void main() {
  setUpAll(() async {
    await loadFont('Pretendard', [
      'assets/fonts/Pretendard-Regular.otf',
      'assets/fonts/Pretendard-Medium.otf',
      'assets/fonts/Pretendard-SemiBold.otf',
      'assets/fonts/Pretendard-Bold.otf',
    ]);
    await loadFont('PhosphorRegular', ['assets/fonts/Phosphor-Regular.ttf']);
    await loadFont('PhosphorFill', ['assets/fonts/Phosphor-Fill.ttf']);
  });
  tearDown(() => Accounts.testOpen = true);

  testWidgets('shots: Settings with two accounts, the hold menu, app lock', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    await a.switchTo(0);
    await t.pumpAndSettle();
    await made[a.list.last.slot]!.createDirectChat('zed');
    made[a.list.last.slot]!.unreadCounts.clear();
    await openSettings(t);
    await expectLater(find.byType(AccountsHost), matchesGoldenFile('shots/ko_24_accounts.png'));
    await t.longPress(find.byKey(const Key('tab-settings')));
    await t.pumpAndSettle();
    await expectLater(find.byType(AccountsHost), matchesGoldenFile('shots/ko_25_accounts_hold.png'));
    await t.tapAt(const Offset(10, 10));
    await t.pumpAndSettle();
    made[0]!.lk.normalPw = 'normal123';
    await bringUp(t, find.byKey(const Key('privacy-row')), find.byType(Scrollable).last);
    await t.pumpAndSettle();
    await tap(t, find.byKey(const Key('privacy-row')));
    await tap(t, find.byKey(const Key('app-lock')));
    await t.enterText(find.byKey(const Key('lock-gate')), 'normal123');
    await tap(t, find.byKey(const Key('lock-gate-ok')));
    await t.dragUntilVisible(find.byKey(const Key('lock-account')), find.byType(ListView).last, const Offset(0, -200));
    await t.pumpAndSettle();
    await expectLater(find.byType(AccountsHost), matchesGoldenFile('shots/ko_26_lock_accounts.png'));
    a.state.stopLive();
  });

  testWidgets('add an account, cancel, add again, switch back and forth', (t) async {
    final (a, made) = await start(t);
    expect(a.list, hasLength(1));
    await openSettings(t);
    await tap(t, find.byKey(const Key('account-add')));
    await tap(t, find.byKey(const Key('auth-cancel-add')));
    expect(a.active, 0);
    expect(a.list, hasLength(1));
    expect(a.state.loggedIn, isTrue);

    await addVia(t, 'mina');
    expect(a.list.map((e) => e.userId), ['@me:test', '@mina:test']);
    expect(a.state.backend.userId, '@mina:test');
    // Settings lists the other account; a tap switches to it.
    await openSettings(t);
    expect(find.byKey(const Key('account-0')), findsOneWidget);
    await tap(t, find.byKey(const Key('account-0')));
    expect(a.active, 0);
    expect(a.state.backend.userId, '@me:test');
    // Holding the Settings tab: every account, mine ticked, and 계정 추가.
    await t.longPress(find.byKey(const Key('tab-settings')));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('switch-0')), findsOneWidget);
    expect(find.byKey(const Key('switch-add')), findsOneWidget);
    await tap(t, find.byKey(Key('switch-${a.list.last.slot}')));
    expect(a.state.backend.userId, '@mina:test');
    a.state.stopLive();
  });

  test('closed while adding an account: opens back on my account, not a stuck sign-up page', () async {
    final lock = FakeLock();
    final store = MemoryBookStore();
    final made = <int, FakeBackend>{};
    Accounts make() => Accounts(
      store: store,
      openSlot: (slot) async => made[slot] ??= FakeBackend(lock: lock),
      eraseSlot: (slot) async => made.remove(slot),
      makeState: (b) => AppState(b, locale: const Locale('ko')),
    );
    final a = make();
    final s = await a.load();
    await s.login('me', 'x');
    await a.noteLogin();
    expect(await a.startAdd(), isTrue);
    expect(a.active, isNot(0));
    // The app is closed here and opened again.
    final again = make();
    final s2 = await again.load();
    expect(again.active, 0);
    expect(s2.backend.userId, '@me:test');
    expect(again.list, hasLength(1));
  });

  testWidgets('the same account can not come twice', (t) async {
    final (a, _) = await start(t);
    await addVia(t, 'me');
    expect(find.text('이미 이 휴대폰에 있는 계정이에요'), findsOneWidget);
    expect(a.list, hasLength(1));
    a.state.stopLive();
  });

  testWidgets('past the limit: a note on Plus and buying (no payment yet)', (t) async {
    final (a, _) = await start(t);
    Accounts.testOpen = false;
    expect(a.limit, 1);
    await openSettings(t);
    await tap(t, find.byKey(const Key('account-add')));
    expect(find.text('계정을 더 쓰려면'), findsOneWidget);
    await tap(t, find.byKey(const Key('accounts-limit-ok')));
    expect(a.adding, isFalse);
    a.plus = true;
    expect(a.limit, 2);
    a.bought = 1;
    expect(a.limit, 3);
    a.bought = 5;
    expect(a.limit, Accounts.most);
    a.state.stopLive();
  });

  testWidgets('account password: chosen accounts leave this phone, the rest opens', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.accountPw = 'account99';
    // Never every account; the choice lives only under that password.
    await a.setEraseList({'@me:test', '@mina:test'}, a.state.backend, 'account99');
    expect(Accounts.eraseUsersIn(lock.notes['account99']!), hasLength(1));
    await a.setEraseList({'@mina:test'}, a.state.backend, 'account99');
    expect(Accounts.eraseUsersIn(lock.notes['account99']!), {'@mina:test'});
    expect(() => a.setEraseList({'@mina:test'}, a.state.backend, 'normal123'), throwsA(anything));
    // Locked while mina is on screen; the account password opens "me".
    await a.state.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), 'account99');
    await tap(t, find.byKey(const Key('lock-open')));
    expect(a.list.map((e) => e.userId), ['@me:test']);
    expect(a.active, 0);
    expect(a.state.backend.userId, '@me:test');
    expect(made.containsKey(mina), isFalse, reason: 'its store is erased');
    expect(a.pendingClose, isEmpty, reason: 'its quiet close reached the server');
    expect(find.text('bob'), findsWidgets);
    expect(find.byKey(const Key('lock-password')), findsNothing);
    a.state.stopLive();
  });

  testWidgets('hide password hides in every account; wrong-try wipe erases every account', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await made[mina]!.createDirectChat('zed');
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    await a.state.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), 'hidden123');
    await tap(t, find.byKey(const Key('lock-open')));
    expect(made[0]!.role, 'hide');
    expect(made[mina]!.role, 'hide');
    // Ten wrong tries: both accounts' chats go.
    await a.state.checkLock();
    await t.pumpAndSettle();
    for (var i = 0; i < 10; i++) {
      await t.enterText(find.byKey(const Key('lock-password')), 'wrong$i-xx');
      await tap(t, find.byKey(const Key('lock-open')));
    }
    expect(made[0]!.rooms, isEmpty);
    expect(made[mina]!.rooms, isEmpty);
    a.state.stopLive();
  });

  testWidgets('hide session keeps no drafts or searches; delete password drops them (검수 F9, U13)', (t) async {
    final (a, made) = await start(t);
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    lock.deletePw = 'delete123';
    final s = a.state;
    await s.setPref('draft:!gone:x', 'old words');
    await s.setPref('draft_at:!gone:x', '5');
    await s.setPref(recentSearchPref, 'secret name');
    await s.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), 'hidden123');
    await tap(t, find.byKey(const Key('lock-open')));
    expect(s.keepsNoTraces, isTrue);
    await s.saveDraft(s.chats.first.roomId, 'typed while hiding');
    expect(s.pref(draftKey(s.chats.first.roomId), ''), isEmpty);
    await s.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), 'delete123');
    await tap(t, find.byKey(const Key('lock-open')));
    expect(s.pref('draft:!gone:x', ''), isEmpty);
    expect(s.pref('draft_at:!gone:x', ''), isEmpty);
    expect(s.pref(recentSearchPref, ''), isEmpty);
    s.stopLive();
  });

  testWidgets('log out: the account leaves, the other one comes on screen', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await a.state.logout();
    await t.pumpAndSettle();
    expect(a.list.map((e) => e.userId), ['@me:test']);
    expect(a.active, 0);
    expect(made.containsKey(mina), isFalse);
    a.state.stopLive();
  });

  testWidgets('hidden accounts: only in a hide session, never in the plain list, slot never reused (Eric 12-04)', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    // Chosen (a hide session, or right after setting the hide password).
    await a.setHidden({'@mina:test'}, a.state.backend, 'hidden123');
    expect((a.store as MemoryBookStore).json, isNot(contains('mina')));
    expect(lock.notes['hidden123'], contains('mina'));
    // Never every account.
    await a.setHidden({'@me:test', '@mina:test'}, a.state.backend, 'hidden123');
    expect(a.hiddenUsers, hasLength(1));
    await a.setHidden({'@mina:test'}, a.state.backend, 'hidden123');

    // Normal password: mina is not listed, not open (no rings, no badges).
    await a.state.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), 'normal123');
    await tap(t, find.byKey(const Key('lock-open')));
    expect(a.list.map((e) => e.userId), ['@me:test']);
    expect(a.sideOf(mina), isNull);
    // Adding an account never takes mina's slot.
    await openSettings(t);
    await tap(t, find.byKey(const Key('account-add')));
    expect(a.active, isNot(mina));
    await tap(t, find.byKey(const Key('auth-cancel-add')));
    expect(made.containsKey(mina), isTrue);

    // Hide password: mina is back (this session only).
    await a.state.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), 'hidden123');
    await tap(t, find.byKey(const Key('lock-open')));
    expect(a.list.map((e) => e.userId), ['@me:test', '@mina:test']);
    expect(a.sideOf(mina), isNotNull);
    expect((a.store as MemoryBookStore).json, isNot(contains('mina')));
    // On screen when the next normal session opens: another account opens.
    await a.switchTo(mina);
    await t.pumpAndSettle();
    await a.state.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), 'normal123');
    await tap(t, find.byKey(const Key('lock-open')));
    expect(a.active, 0);
    expect(a.list.map((e) => e.userId), ['@me:test']);
    expect(find.byKey(const Key('lock-password')), findsNothing);

    // A hidden account chosen for the account password (in a hide session)
    // goes too, though that session never sees the hidden list.
    Future<void> unlock(String pw) async {
      await a.state.checkLock();
      await t.pumpAndSettle();
      await t.enterText(find.byKey(const Key('lock-password')), pw);
      await tap(t, find.byKey(const Key('lock-open')));
    }

    lock.accountPw = 'account99';
    await unlock('hidden123');
    await a.setEraseList({'@mina:test'}, a.state.backend, 'account99');
    expect((a.store as MemoryBookStore).json, isNot(contains('mina')));
    await unlock('account99');
    expect(made.containsKey(mina), isFalse, reason: 'its store is erased');
    expect(a.list.map((e) => e.userId), ['@me:test']);
    await unlock('hidden123');
    expect(a.list.map((e) => e.userId), ['@me:test'], reason: 'gone from the hide session too');
    a.state.stopLive();
  });

  testWidgets('app lock page shows the same rows whether or not extra passwords are set (Eric 12-04)', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    Future<List<String>> texts() async {
      await tap(t, find.byKey(const Key('app-lock')));
      await t.enterText(find.byKey(const Key('lock-gate')), 'normal123');
      await tap(t, find.byKey(const Key('lock-gate-ok')));
      final out = find.byType(Text).evaluate().map((e) => (e.widget as Text).data ?? '').toList();
      await tap(t, find.byType(GlassBack).last);
      return out;
    }

    await openSettings(t);
    await bringUp(t, find.byKey(const Key('privacy-row')), find.byType(Scrollable).last);
    await t.pumpAndSettle();
    await tap(t, find.byKey(const Key('privacy-row')));
    final before = await texts();
    lock.hidePw = 'hidden123';
    lock.deletePw = 'delete123';
    lock.accountPw = 'account99';
    lock.notes['account99'] = '{"erase":["@mina:test"]}';
    final after = await texts();
    expect(after, before);
    expect(before.any((x) => x.contains('켜짐') || x.contains('골랐어요')), isFalse);
    // A tap always opens "set a new one".
    await tap(t, find.byKey(const Key('app-lock')));
    await t.enterText(find.byKey(const Key('lock-gate')), 'normal123');
    await tap(t, find.byKey(const Key('lock-gate-ok')));
    await tap(t, find.byKey(const Key('lock-account')));
    expect(find.byKey(const Key('password-new')), findsOneWidget);
    await t.enterText(find.byKey(const Key('password-new')), 'account77');
    await t.enterText(find.byKey(const Key('password-again')), 'account77');
    await tap(t, find.byKey(const Key('password-save')));
    // Then the accounts, starting empty (the old choice is gone with the
    // old password).
    expect(find.byKey(const Key('account-pick-save')), findsOneWidget);
    expect(find.byIcon(Ic.check), findsNothing);
    expect(lock.notes.containsKey('account99'), isFalse);
    a.state.stopLive();
  });

  // ---- 검수 2026-12-04 (새 기능 이후 다시): hidden accounts and resets ----
  Future<void> unlockWith(WidgetTester t, Accounts a, String pw) async {
    await a.state.checkLock();
    await t.pumpAndSettle();
    await t.enterText(find.byKey(const Key('lock-password')), pw);
    await tap(t, find.byKey(const Key('lock-open')));
  }

  testWidgets('검수 1204 N1: a hidden account takes its phone address off the server', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    await made[mina]!.setPush('gw', 'phone-token', 'app');
    await a.setHidden({'@mina:test'}, a.state.backend, 'hidden123');
    expect(made[mina]!.pushes.last.$2, '', reason: 'hidden account still carries the phone address');
    expect(made[0]!.pushes.where((p) => p.$2.isEmpty), isEmpty, reason: 'the shown account lost its address');
    a.state.stopLive();
  });

  testWidgets('검수 1204 N2: an account closed from a log-in screen leaves even from the background', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await a.switchTo(0);
    await t.pumpAndSettle();
    expect(a.list, hasLength(2));
    made[mina]!.unlinkOrder = true;
    made[mina]!.syncReturns = true;
    await a.wakeOthers(notify: false);
    await t.pumpAndSettle();
    expect(a.list.map((e) => e.userId), ['@me:test']);
    expect(a.sideOf(mina), isNull);
    a.state.stopLive();
  });

  testWidgets('검수 1204 W1: the wrong-try wipe also erases a hidden account', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await made[mina]!.createDirectChat('zed');
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    await a.setHidden({'@mina:test'}, a.state.backend, 'hidden123');
    await unlockWith(t, a, 'normal123');
    expect(a.list.map((e) => e.userId), ['@me:test']);
    // A thief guesses ten times.
    await a.state.checkLock();
    await t.pumpAndSettle();
    for (var i = 0; i < 10; i++) {
      await t.enterText(find.byKey(const Key('lock-password')), 'wrong$i-xx');
      await tap(t, find.byKey(const Key('lock-open')));
    }
    expect(made[0]!.rooms, isEmpty);
    expect(made[mina]?.rooms ?? const [], isEmpty, reason: 'hidden account chats survived the wipe');
    a.state.stopLive();
  });

  testWidgets('검수 1204 W2: a forced new hide password (normal session) leaves no hidden account behind', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await made[mina]!.createDirectChat('zed');
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    await a.setHidden({'@mina:test'}, a.state.backend, 'hidden123');
    await unlockWith(t, a, 'normal123');
    // The attacker (normal password) sets a new hide password.
    await openSettings(t);
    await bringUp(t, find.byKey(const Key('privacy-row')), find.byType(Scrollable).last);
    await t.pumpAndSettle();
    await tap(t, find.byKey(const Key('privacy-row')));
    await tap(t, find.byKey(const Key('app-lock')));
    await t.enterText(find.byKey(const Key('lock-gate')), 'normal123');
    await tap(t, find.byKey(const Key('lock-gate-ok')));
    await tap(t, find.byKey(const Key('lock-hide')));
    await t.enterText(find.byKey(const Key('password-new')), 'attack777');
    await t.enterText(find.byKey(const Key('password-again')), 'attack777');
    await tap(t, find.byKey(const Key('password-save')));
    await t.pumpAndSettle();
    // Back out of the pick page without choosing.
    while (find.byType(GlassBack).evaluate().isNotEmpty) {
      await tap(t, find.byType(GlassBack).last);
    }
    await unlockWith(t, a, 'attack777');
    expect(a.list.map((e) => e.userId), ['@me:test'], reason: 'new hide password must not open the hidden account');
    expect(made.containsKey(mina), isFalse, reason: 'hidden account store left on the phone (orphan)');
    a.state.stopLive();
  });

  testWidgets('검수 1204 X1: a hidden account opens in the hide session WITH its own hidden chats', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await made[mina]!.createDirectChat('zed');
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    await a.setHidden({'@mina:test'}, a.state.backend, 'hidden123');
    await unlockWith(t, a, 'normal123');
    await unlockWith(t, a, 'hidden123');
    expect(a.list.map((e) => e.userId), contains('@mina:test'));
    expect(made[mina]!.role, 'hide', reason: 'hidden account opened in a normal session: its hidden chats stay out of sight');
    a.state.stopLive();
  });

  testWidgets('검수 1204 X2: the delete password also erases chosen chats inside a hidden account', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    final zed = await made[mina]!.createDirectChat('zed');
    await made[mina]!.setQuietLists(const [], [zed]);
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    lock.deletePw = 'delete123';
    await a.setHidden({'@mina:test'}, a.state.backend, 'hidden123');
    await unlockWith(t, a, 'normal123');
    // Coerced: the delete password.
    await unlockWith(t, a, 'delete123');
    expect(made[mina]?.role, 'delete', reason: 'the hidden account never ran its delete list (chats kept on the phone)');
    a.state.stopLive();
  });

  testWidgets('검수 1204 X3: a chat opened on a table / in the list in a hide session leaves no id after it', (t) async {
    final (a, made) = await start(t);
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.hidePw = 'hidden123';
    final zed = await made[0]!.createDirectChat('zed');
    await made[0]!.setQuietLists([zed], const []);
    await unlockWith(t, a, 'hidden123');
    await a.state.setPref('chat_expand', zed);
    await a.state.setPref('chat_tables', zed);
    await a.state.setPref('chat_tables_tucked', '0:$zed');
    await unlockWith(t, a, 'normal123');
    expect(a.state.pref('chat_expand', ''), isNot(contains(zed)));
    expect(a.state.pref('chat_tables', ''), isNot(contains(zed)));
    expect(a.state.pref('chat_tables_tucked', ''), isNot(contains(zed)));
    a.state.stopLive();
  });

  testWidgets('검수 1204 P3: the account password goes to the log-in screen only for the chosen accounts', (t) async {
    final (a, made) = await start(t);
    await addVia(t, 'mina');
    final mina = a.active;
    await a.switchTo(0);
    await t.pumpAndSettle();
    final lock = made[0]!.lk;
    lock.normalPw = 'normal123';
    lock.accountPw = 'account99';
    await a.setEraseList({'@mina:test'}, a.state.backend, 'account99');
    expect(made[mina]!.loginCopies[3], 'account99');
    expect(made[0]!.loginCopies.containsKey(3), isFalse);
    await a.clearAccountLogins();
    expect(made[mina]!.loginCopies.containsKey(3), isFalse);
    a.state.stopLive();
  });
}
