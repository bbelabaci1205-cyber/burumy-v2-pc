// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Several accounts on one phone, switched like Telegram (Eric 2026-11-27).
// One account is free; Plus includes a second, a third can be bought.
// Each account keeps its own encrypted store ("slot"); the app lock is one
// for the whole phone.
//
// Eric 2026-12-04 ("티 안 나게 하는 게 핵심"):
// - The fourth lock password ("account") takes the accounts chosen right
//   after setting it off this phone. On the new engine each of them then
//   leaves its chats quietly, one at a time, much later, and ends
//   (Backend.quietClose): calls and messages to it just go unanswered.
// - The hide password can hide whole accounts. They are listed only in the
//   hide password's sealed note (engine lock.rs), never in the plain list,
//   so a normal session neither shows, opens, rings nor counts them.
import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import 'app_state.dart';
import 'backend.dart';

/// Where the list of accounts is kept (keychain on phones).
abstract class AccountBookStore {
  Future<String?> read();
  Future<void> write(String json);
}

class MemoryBookStore implements AccountBookStore {
  String? json;
  @override
  Future<String?> read() async => json;
  @override
  Future<void> write(String j) async => json = j;
}

class AccountEntry {
  AccountEntry(this.slot, this.userId);
  final int slot;
  final String userId;
  Map<String, Object> toJson() => {'slot': slot, 'user': userId};
}

class Accounts extends ChangeNotifier {
  Accounts({required this.store, required this.openSlot, required this.eraseSlot, required this.makeState, this.onShown, this.slotUsed});

  /// At most three accounts on one phone (Telegram).
  static const most = 3;

  /// Storage slots: room for the shown accounts plus hidden ones, so a
  /// hidden account never makes "add" look full.
  static const slotCount = most * 2 + 1;

  /// TEST ONLY until payments open: lets testers add accounts without
  /// buying (Plus / one-off purchase opens 3–6 months after launch).
  /// MUST be false in launch builds.
  static bool testOpen = const bool.fromEnvironment('BURUMY_ACCOUNTS_TEST', defaultValue: true);

  /// Test builds: a quiet close runs in seconds instead of days.
  static bool quietFast = const bool.fromEnvironment('BURUMY_QUIET_FAST');

  final AccountBookStore store;
  final Future<Backend> Function(int slot) openSlot;

  /// Removes what this phone keeps for a slot (its store and login).
  final Future<void> Function(int slot) eraseSlot;
  final AppState Function(Backend b) makeState;

  /// Called with the state that is now on screen (after a switch).
  final Future<void> Function(AppState s)? onShown;

  /// Whether this phone keeps anything for a slot (a hidden account's slot
  /// is not in the plain list, and must never be handed out again).
  final Future<bool> Function(int slot)? slotUsed;

  /// Logged-in accounts shown now, in the order they were added.
  List<AccountEntry> list = [];

  /// The slot on screen.
  int active = 0;

  /// Accounts on the list in this session only because the hide password
  /// opened it (from its sealed note; never written to the plain list).
  Set<int> hiddenShown = {};

  /// Slots taken off by the account password whose quiet close could not
  /// reach the server yet (offline): tried again on the next start. Shown
  /// nowhere.
  List<int> pendingClose = [];

  /// Bought extra accounts (store purchase, later) and Plus (includes one).
  int bought = 0;
  bool plus = false;

  /// Slot to go back to when adding an account is cancelled.
  int? _back;

  late AppState state;

  /// Other accounts, open in the background (notifications, badges).
  final side = <int, Backend>{};

  /// Shown accounts count against the limit (hidden ones don't: counting
  /// them would tell a normal session they exist).
  int get limit => math.min(most, 1 + (plus ? 1 : 0) + bought + (testOpen ? most : 0));
  bool get canAdd => list.where((e) => !hiddenShown.contains(e.slot)).length < limit;
  bool get adding => _back != null;
  List<AccountEntry> get others => [
    for (final e in list)
      if (e.slot != active) e,
  ];

  /// Two or more accounts on screen (hide / account choices make sense).
  bool get several => list.length >= 2;

  int get _plainActive {
    if (!hiddenShown.contains(active)) return active;
    return list.where((e) => !hiddenShown.contains(e.slot)).firstOrNull?.slot ?? active;
  }

  Future<void> _save() => store.write(
    jsonEncode({
      'accounts': [
        for (final e in list)
          if (!hiddenShown.contains(e.slot)) e.toJson(),
      ],
      // A hidden account on screen is never written as the one to open.
      'active': _plainActive,
      'closing': pendingClose,
      'bought': bought,
      'plus': plus,
    }),
  );

  /// Reads the list and opens the account on screen (and the others in the
  /// background).
  Future<AppState> load() async {
    final raw = await store.read();
    if (raw != null) {
      try {
        final j = jsonDecode(raw) as Map<String, dynamic>;
        list = [for (final e in (j['accounts'] as List? ?? const [])) AccountEntry(e['slot'] as int, e['user'] as String)];
        active = j['active'] as int? ?? 0;
        pendingClose = [...(j['closing'] as List? ?? const []).cast<int>()];
        bought = j['bought'] as int? ?? 0;
        plus = j['plus'] as bool? ?? false;
      } catch (_) {}
    }
    // The app was closed while adding an account (the empty slot was on
    // screen): open where I was, not a sign-up page with no way back.
    var b = await openSlot(active);
    if (list.isNotEmpty && !list.any((e) => e.slot == active)) {
      if (b.loggedIn && b.userId != null && !list.any((e) => e.userId == b.userId)) {
        // Signed up just before closing: keep it.
        list = [...list, AccountEntry(active, b.userId!)];
      } else {
        final empty = active;
        active = list.first.slot;
        try {
          await eraseSlot(empty);
        } catch (_) {}
        b = await openSlot(active);
      }
      await _save();
    }
    state = makeState(b)..accounts = this;
    // An older install: the one logged-in account is slot 0.
    if (list.isEmpty && b.loggedIn && b.userId != null) {
      list = [AccountEntry(active, b.userId!)];
      await _save();
    }
    for (final e in others) {
      try {
        side[e.slot] = await openSlot(e.slot);
      } catch (_) {}
    }
    if (pendingClose.isNotEmpty) unawaited(retryPending());
    return state;
  }

  Future<void> _show(Backend b) async {
    state.stopLive();
    state = makeState(b)..accounts = this;
    await _save();
    notifyListeners();
    await onShown?.call(state);
  }

  /// Puts another account on screen.
  Future<void> switchTo(int slot) async {
    if (slot == active) return;
    side[active] = state.backend;
    final b = side.remove(slot) ?? await openSlot(slot);
    active = slot;
    await _show(b);
  }

  /// "계정 추가": an empty slot goes on screen with the sign-in page.
  /// False when the limit is reached (needs Plus or a purchase).
  Future<bool> startAdd() async {
    if (!canAdd || adding) return false;
    final used = {for (final e in list) e.slot, active, ...side.keys, ...pendingClose};
    // Hidden accounts' slots are not in the list: skip every slot this
    // phone keeps anything for.
    int? slot;
    for (var i = 0; i < slotCount; i++) {
      if (used.contains(i)) continue;
      if (await (slotUsed?.call(i) ?? Future.value(false))) continue;
      slot = i;
      break;
    }
    if (slot == null) return false;
    await eraseSlot(slot);
    _back = active;
    side[active] = state.backend;
    active = slot;
    await _show(await openSlot(slot));
    return true;
  }

  /// Back to the account I came from, forgetting the empty slot.
  Future<void> cancelAdd() async {
    final back = _back;
    if (back == null) return;
    _back = null;
    final slot = active;
    state.stopLive();
    await eraseSlot(slot);
    active = back;
    await _show(side.remove(back) ?? await openSlot(back));
  }

  /// After a sign-in on screen. False (and signed out again) when that
  /// account is already on this phone.
  Future<bool> noteLogin() async {
    final me = state.backend.userId;
    if (me == null) return true;
    if (list.any((e) => e.userId == me && e.slot != active)) {
      try {
        await state.backend.logout();
      } catch (_) {}
      await cancelAdd();
      return false;
    }
    list = [...list.where((e) => e.slot != active), AccountEntry(active, me)];
    _back = null;
    await _save();
    notifyListeners();
    return true;
  }

  /// After "로그아웃": this account leaves the phone; another one (if
  /// any) comes on screen.
  Future<void> afterLogout() async {
    final gone = active;
    list = list.where((e) => e.slot != gone).toList();
    hiddenShown.remove(gone);
    if (list.isEmpty) {
      await _save();
      notifyListeners();
      return;
    }
    active = list.first.slot;
    await _show(side.remove(active) ?? await openSlot(active));
    await eraseSlot(gone);
  }

  // ---- lock sessions (hide / account passwords) ----

  /// A lock session opened (AppState.unlock) with `role` and that
  /// password's sealed note.
  Future<void> sessionOpened(String role, String note) async {
    if (role == 'hide') return _showHidden(note);
    await _putAwayHidden();
    // The delete password erases what each account chose, hidden accounts
    // too: they are opened only for that, then put away again (검수
    // 2026-12-04 X2: their chosen chats stayed on the phone).
    if (role == 'delete') await _deleteInUnlisted();
    if (role == 'account') await eraseChosen(eraseUsersIn(note), hidden: _hiddenIn(note, 'slots'));
  }

  /// {slot, user} entries a note keeps under `key`.
  static List<AccountEntry> _hiddenIn(String note, String key) {
    try {
      final j = jsonDecode(note) as Map<String, dynamic>;
      return [for (final e in (j[key] as List? ?? const [])) AccountEntry(e['slot'] as int, e['user'] as String)];
    } catch (_) {
      return [];
    }
  }

  /// The accounts an account-password note names.
  static Set<String> eraseUsersIn(String note) {
    try {
      final j = jsonDecode(note) as Map<String, dynamic>;
      return {...(j['erase'] as List? ?? const []).cast<String>()};
    } catch (_) {
      return {};
    }
  }

  /// Hide session: the hidden accounts come on the list (this session only).
  Future<void> _showHidden(String note) async {
    for (final e in _hiddenIn(note, 'accounts')) {
      if (list.any((x) => x.slot == e.slot || x.userId == e.userId)) continue;
      // Taken off by the account password since (its store is gone).
      if (slotUsed != null && !await slotUsed!(e.slot)) continue;
      list = [...list, e];
      hiddenShown.add(e.slot);
      try {
        final b = await openSlot(e.slot);
        // Its own hidden chats show too (검수 2026-12-04 X1).
        await b.startSession('hide');
        side[e.slot] = b;
      } catch (_) {}
    }
    notifyListeners();
  }

  /// Any other session: hidden accounts go off the list and are closed (no
  /// notification, ring or badge from them).
  Future<void> _putAwayHidden() async {
    if (hiddenShown.isEmpty) return;
    final away = {...hiddenShown};
    if (away.contains(active)) {
      final keep = list.firstWhere((e) => !away.contains(e.slot)).slot;
      side[active] = state.backend;
      active = keep;
      state.stopLive();
      state = makeState(side.remove(keep) ?? await openSlot(keep))..accounts = this;
    }
    for (final s in away) {
      side.remove(s);
    }
    list = list.where((e) => !away.contains(e.slot)).toList();
    hiddenShown = {};
    await _save();
    notifyListeners();
  }

  /// The users hidden now (known only in a hide session, or right after
  /// choosing).
  Set<String> get hiddenUsers => {
    for (final e in list)
      if (hiddenShown.contains(e.slot)) e.userId,
  };

  /// Accounts to hide, chosen in a hide session (or right after setting the
  /// hide password): written only to that password's note. One account
  /// always stays shown. They stay on screen until the next lock.
  Future<void> setHidden(Set<String> users, Backend lockOwner, String hidePassword) async {
    var pick = list.where((e) => users.contains(e.userId)).toList();
    if (pick.length >= list.length) pick = pick.skip(1).toList();
    await lockOwner.setLockNote(
      hidePassword,
      'hide',
      jsonEncode({
        'accounts': [for (final e in pick) e.toJson()],
      }),
    );
    hiddenShown = {for (final e in pick) e.slot};
    // Their phone address comes off our server, so nothing there ties a
    // hidden account to this phone (검수 2026-12-04).
    for (final e in pick) {
      final b = e.slot == active ? state.backend : side[e.slot];
      if (b != null && b.loggedIn) await b.setPush('', '', '').catchError((_) {});
    }
    await _save();
    notifyListeners();
  }

  /// Accounts the account password takes off (chosen right after setting
  /// it): written only to that password's note. Never every account. A
  /// hidden one (chosen in a hide session) is kept with its slot, because
  /// the account password session never sees the hidden list.
  Future<void> setEraseList(Set<String> users, Backend lockOwner, String accountPassword) async {
    var pick = list.where((e) => users.contains(e.userId)).toList();
    if (pick.length >= list.length) pick = pick.skip(1).toList();
    // The same password at a log-in screen (a new device) closes a chosen
    // account quietly and reads "wrong password" (Eric 12-04): only the
    // chosen accounts keep that log-in copy.
    for (final e in list) {
      final b = e.slot == active ? state.backend : side[e.slot];
      try {
        await b?.setLoginPassword(3, pick.contains(e) ? accountPassword : null);
      } catch (_) {}
    }
    await lockOwner.setLockNote(
      accountPassword,
      'account',
      jsonEncode({
        'erase': [for (final e in pick) e.userId],
        'slots': [
          for (final e in pick)
            if (hiddenShown.contains(e.slot)) e.toJson(),
        ],
      }),
    );
  }

  /// The account password was typed: the chosen accounts leave this phone
  /// at once; each then leaves its chats quietly much later and ends
  /// (Backend.quietClose). Offline: kept out of sight and tried again.
  Future<void> eraseChosen(Set<String> users, {List<AccountEntry> hidden = const []}) async {
    final chosen = {
      for (final e in list)
        if (users.contains(e.userId)) e.slot,
    };
    if (chosen.length >= list.length) chosen.clear();
    // Hidden accounts (not on this session's list): their slot, if it still
    // holds that same account.
    for (final e in hidden) {
      if (list.any((x) => x.slot == e.slot) || pendingClose.contains(e.slot)) continue;
      if (slotUsed != null && !await slotUsed!(e.slot)) continue;
      try {
        final b = await openSlot(e.slot);
        if (b.userId == e.userId) {
          await _close(e.slot, b);
        }
      } catch (_) {}
    }
    if (chosen.isEmpty) return;
    if (chosen.contains(active)) {
      final keep = list.firstWhere((e) => !chosen.contains(e.slot)).slot;
      side[active] = state.backend;
      active = keep;
      state.stopLive();
      state = makeState(side.remove(keep) ?? await openSlot(keep))..accounts = this;
    }
    list = list.where((e) => !chosen.contains(e.slot)).toList();
    hiddenShown.removeAll(chosen);
    pendingClose = {...pendingClose, ...chosen}.toList();
    await _save();
    notifyListeners();
    for (final slot in chosen) {
      await _close(slot, side.remove(slot) ?? await openSlot(slot));
    }
  }

  /// Quiet closes that could not reach the server before.
  Future<void> retryPending() async {
    for (final slot in [...pendingClose]) {
      try {
        await _close(slot, side.remove(slot) ?? await openSlot(slot));
      } catch (_) {}
    }
  }

  Future<void> _close(int slot, Backend b) async {
    try {
      if (b.loggedIn) await b.quietClose(fast: quietFast).timeout(const Duration(seconds: 60));
    } catch (e) {
      if ('$e'.contains('not available')) {
        // The old engine has no quiet close: erase the chats here and sign
        // out (the server account stays, as before 12-04).
        await _quietlyRemove(b);
      } else {
        // Offline: the next start tries again (a hidden one waits for the
        // next account-password session, so the plain book never names it).
        return;
      }
    }
    try {
      await eraseSlot(slot);
    } catch (_) {}
    pendingClose = pendingClose.where((s) => s != slot).toList();
    await _save();
  }

  Future<void> _quietlyRemove(Backend b) async {
    try {
      await b.eraseEverything();
    } catch (_) {}
    try {
      await b.logout().timeout(const Duration(seconds: 8));
    } catch (_) {}
  }

  /// Hide / delete passwords act on every account on the phone.
  Future<void> startSessionOthers(String role) async {
    for (final b in side.values) {
      try {
        await b.startSession(role);
      } catch (_) {}
    }
  }

  /// Too many wrong tries: every account's chats go, not only the one on
  /// screen.
  Future<void> eraseOthers() async {
    for (final b in side.values) {
      try {
        await b.eraseEverything();
      } catch (_) {}
    }
    // Hidden accounts are on no list in this session: they go too (검수
    // 2026-12-04 W1: a wipe left them on the phone).
    await dropUnlisted();
  }

  Future<void> _deleteInUnlisted() async {
    final used = slotUsed;
    if (used == null) return;
    final keep = {for (final e in list) e.slot, active, ...side.keys, ...pendingClose, if (_back != null) _back!};
    for (var i = 0; i < slotCount; i++) {
      if (keep.contains(i)) continue;
      try {
        if (!await used(i)) continue;
        final b = await openSlot(i);
        if (b.loggedIn) await b.startSession('delete');
      } catch (_) {}
    }
  }

  /// A new account password starts with nothing chosen: no account keeps
  /// the old password's log-in copy.
  Future<void> clearAccountLogins() async {
    for (final b in [state.backend, ...side.values]) {
      try {
        await b.setLoginPassword(3, null);
      } catch (_) {}
    }
  }

  /// Erases every account this phone keeps that is not on the list now
  /// (hidden accounts outside a hide session). Used by the wrong-try wipe
  /// and when the hide password is set or removed outside a hide session:
  /// the old hide note is gone, so what it hid must not stay behind
  /// (검수 2026-12-04 W2). Quiet closes still waiting keep their slot.
  Future<void> dropUnlisted() async {
    final used = slotUsed;
    if (used == null) return;
    final keep = {for (final e in list) e.slot, active, ...side.keys, ...pendingClose, if (_back != null) _back!};
    for (var i = 0; i < slotCount; i++) {
      if (keep.contains(i) || hiddenShown.contains(i)) continue;
      try {
        if (await used(i)) await eraseSlot(i);
      } catch (_) {}
    }
  }

  /// A push wake-up: the other accounts fetch too (and show notices while
  /// the app is in the background).
  Future<void> wakeOthers({required bool notify}) async {
    final gone = <int>[];
    for (final e in side.entries) {
      final b = e.value;
      if (!b.loggedIn) continue;
      try {
        await b.sync(wait: Duration.zero);
        // My phone closed this account (its delete password was typed on
        // a log-in screen): it leaves this phone now, even from the
        // background (검수 2026-12-04).
        if (b.takePcOrders().$2) {
          gone.add(e.key);
          continue;
        }
        if (notify) await AppState.showNotices?.call(b);
      } catch (_) {}
    }
    for (final slot in gone) {
      final b = side.remove(slot);
      try {
        await b?.logout();
      } catch (_) {}
      list = list.where((x) => x.slot != slot).toList();
      hiddenShown.remove(slot);
      await eraseSlot(slot);
    }
    if (gone.isNotEmpty) await _save();
    notifyListeners();
  }

  /// Unread chats of another account (its badge in the list).
  Future<int> unreadOf(int slot) async {
    final b = side[slot];
    if (b == null || !b.loggedIn) return 0;
    try {
      return (await b.chats()).where((c) => c.unread > 0).length;
    } catch (_) {
      return 0;
    }
  }

  String nameOf(AccountEntry e) => e.userId;

  @visibleForTesting
  Backend? sideOf(int slot) => side[slot];
}
