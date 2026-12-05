// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 조용한 목록 (Eric 2026-12-04, "부루미 디자인 새 방향 찾기"): the chats I
// choose fold into one row at the bottom of the chat list, "나중에 볼 대화
// N개", so family and close people stay on top. What folds is picked one
// by one: by kind (alerts-off chats, groups, channels) and room by room
// (in, or kept out even when its kind folds). Always, or between two
// times on the days I pick (e.g. 21:00–08:00). A long press on the row
// rests it until the time window ends (or until pressed again).
//
// It only changes how the list looks on this phone: alerts stay as they
// are (that is 알림 끄기), and nothing here reaches the server. Not to be
// mixed up with the hide / delete password lists (backend.quietLists).
import 'app_state.dart';
import 'backend.dart';
import 'night.dart';

class QuietFold {
  const QuietFold._();

  /// The switch (설정 → 대화 → 조용한 목록).
  static const onKey = 'quiet_fold';

  /// 'always' (default) or 'time'.
  static const modeKey = 'quiet_fold_mode';

  /// Minutes after midnight; default 21:00–08:00 (Eric's example).
  static const fromKey = 'quiet_fold_from', toKey = 'quiet_fold_to';
  static const defaultFrom = 21 * 60, defaultTo = 8 * 60;

  /// Days the window starts on, '1'..'7' = Monday..Sunday (all by default).
  static const daysKey = 'quiet_fold_days';

  /// Kinds that fold. Muted chats and channels by default, groups not.
  static const mutedKey = 'quiet_fold_muted', groupsKey = 'quiet_fold_groups', channelsKey = 'quiet_fold_channels';

  /// Rooms picked by hand ("넣기") and rooms kept out ("빼기"), comma lists.
  static const roomsKey = 'quiet_fold_rooms', keepKey = 'quiet_fold_keep';

  /// A chat with an unseen mention of me comes back up to the list.
  /// Off by default: the folded row shows a green @ instead.
  static const mentionOutKey = 'quiet_fold_mention_out';

  /// Resting until this time (ms since epoch); -1 = until pressed again.
  static const pauseKey = 'quiet_fold_pause';

  /// The folded chats are showing under the row.
  static const openKey = 'quiet_fold_open';

  /// The row's id in the chat list.
  static const rowId = 'quietfold:';

  static bool on(AppState s) => s.on(onKey);
  static String mode(AppState s) => s.pref(modeKey, 'always');
  static int from(AppState s) => int.tryParse(s.pref(fromKey, '')) ?? defaultFrom;
  static int to(AppState s) => int.tryParse(s.pref(toKey, '')) ?? defaultTo;
  static String days(AppState s) => s.pref(daysKey, '1234567');
  static bool muted(AppState s) => s.on(mutedKey, fallback: true);
  static bool groups(AppState s) => s.on(groupsKey);
  static bool channels(AppState s) => s.on(channelsKey, fallback: true);
  static bool mentionOut(AppState s) => s.on(mentionOutKey);
  static bool isOpen(AppState s) => s.on(openKey);
  static Set<String> rooms(AppState s) => _set(s.pref(roomsKey, ''));
  static Set<String> kept(AppState s) => _set(s.pref(keepKey, ''));
  static Set<String> _set(String v) => {
    for (final x in v.split(','))
      if (x.isNotEmpty) x,
  };

  /// Inside the chosen time (always true for 'always'). A window that
  /// crosses midnight belongs to the day it started on.
  static bool inWindow(AppState s, DateTime now) => inWindowOf(mode(s), from(s), to(s), days(s), now);

  static bool inWindowOf(String mode, int from, int to, String days, DateTime now) {
    if (mode != 'time') return true;
    if (!Night.inWindow(from, to, now)) return false;
    final m = now.hour * 60 + now.minute;
    final started = from < to || m >= from ? now : now.subtract(const Duration(days: 1));
    return days.contains('${started.weekday}');
  }

  /// When the current window ends (for a rest that lasts until then).
  static DateTime windowEnd(AppState s, DateTime now) {
    final end = DateTime(now.year, now.month, now.day, to(s) ~/ 60, to(s) % 60);
    return end.isAfter(now) ? end : end.add(const Duration(days: 1));
  }

  static bool paused(AppState s, DateTime now) {
    final v = int.tryParse(s.pref(pauseKey, '')) ?? 0;
    return v == -1 || v > now.millisecondsSinceEpoch;
  }

  /// Folding right now.
  static bool active(AppState s, DateTime now) => on(s) && inWindow(s, now) && !paused(s, now);

  /// The resting row shows (switched on, in time, resting).
  static bool resting(AppState s, DateTime now) => on(s) && inWindow(s, now) && paused(s, now);

  /// Rows that never fold: 저장한 메시지 and the app's own rows.
  static bool _special(AppState s, ChatPreview c) =>
      c.roomId == s.savedRoomId ||
      c.roomId == rowId ||
      c.roomId.startsWith('aifriend:') ||
      c.roomId.startsWith('pcsafety:') ||
      c.roomId.startsWith('community:') ||
      c.roomId.startsWith('dminbox:');

  /// What its kind says (before the one-by-one picks).
  static bool byKind(AppState s, ChatPreview c) => (muted(s) && c.muted) || (channels(s) && c.isChannel) || (groups(s) && !c.isDirect && !c.isChannel);

  /// This chat goes into the quiet list (when it is folding). Picked by
  /// hand wins; a pinned chat only by hand.
  static bool covers(AppState s, ChatPreview c) {
    if (_special(s, c)) return false;
    if (rooms(s).contains(c.roomId)) return true;
    if (kept(s).contains(c.roomId) || c.pinned) return false;
    return byKind(s, c);
  }

  /// Puts a chat in, or takes it out, whatever its kind says.
  static Future<void> setRoom(AppState s, ChatPreview c, bool inList) async {
    final r = rooms(s)..remove(c.roomId);
    final k = kept(s)..remove(c.roomId);
    if (inList && !(byKind(s, c) && !c.pinned)) r.add(c.roomId);
    if (!inList && byKind(s, c) && !c.pinned) k.add(c.roomId);
    await s.setPref(roomsKey, r.join(','));
    await s.setPref(keepKey, k.join(','));
  }

  /// The list split into what stays on top and what folds. [mentions]
  /// gives a chat's unseen mentions of me (core/chat_marks.dart).
  static ({List<ChatPreview> shown, List<ChatPreview> folded}) split(AppState s, List<ChatPreview> chats, int Function(String roomId) mentions) {
    final shown = <ChatPreview>[], folded = <ChatPreview>[];
    final out = mentionOut(s);
    for (final c in chats) {
      (covers(s, c) && !(out && mentions(c.roomId) > 0) ? folded : shown).add(c);
    }
    return (shown: shown, folded: folded);
  }

  /// Long press on the row: rest (until the window ends, or until pressed
  /// again for 'always'), or fold again.
  static Future<void> toggleRest(AppState s, DateTime now) async {
    if (paused(s, now)) return s.setPref(pauseKey, '');
    await s.setPref(openKey, '');
    await s.setPref(pauseKey, mode(s) == 'time' ? '${windowEnd(s, now).millisecondsSinceEpoch}' : '-1');
  }

  /// The row stands in for the folded chats in the list.
  static ChatPreview row(List<ChatPreview> folded) =>
      ChatPreview(roomId: rowId, name: '', isDirect: false, encrypted: true, unread: folded.fold(0, (a, c) => a + c.unread), last: null);
}
