// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 조용한 목록 (Eric 2026-12-04): the "나중에 볼 대화 N개" row at the bottom
// of the chat list, its settings page (설정 → 대화 → 조용한 목록) and the
// page for picking chats one by one. Rules: core/quiet_fold.dart.
//
// Row (mockup "beyond-telegram" panel 3): a rounded card inset 12 pt from
// the sides, the chat row's height (76), up to four small faces (32,
// overlapping by 10, ringed in the card colour), name + names line, grey
// unread count, a green @ when someone there mentioned me, a caret.
// Tap shows / hides the folded chats under it; long press rests it.
import 'dart:async';

import 'package:flutter/cupertino.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../core/chat_marks.dart';
import '../core/night.dart';
import '../core/quiet_fold.dart';
import '../design/icons.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'chat_list_page.dart' show MarkDot, UnreadBadge;
import 'chat_row_actions.dart' show hiddenKey;
import 'common.dart';
import 'ios.dart';
import 'ios_route.dart';
import 'settings_kit.dart';
import 'stories.dart' show showStoryToast;

/// Small faces on the row.
const _face = 32.0, _faceStep = 22.0, _faces = 4;

class QuietFoldRow extends StatelessWidget {
  const QuietFoldRow({super.key, required this.folded});

  /// The chats folded under it (empty while resting).
  final List<ChatPreview> folded;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final s = AppScope.of(context);
    final now = s.backend.clock;
    final resting = folded.isEmpty && QuietFold.resting(s, now);
    final open = QuietFold.isOpen(s);
    Future<void> rest() async {
      unawaited(HapticFeedback.mediumImpact());
      // The row is rebuilt (resting / folded) before the toast: say it
      // from the page, which stays.
      final page = ModalRoute.of(context)?.subtreeContext ?? context;
      final was = QuietFold.paused(s, now);
      await QuietFold.toggleRest(s, now);
      if (page.mounted) showStoryToast(page, was ? l.quietFoldResumed : l.quietFoldRested);
    }

    final faces = folded.take(_faces).toList();
    final unread = folded.where((c) => c.unread > 0).length;
    final timed = QuietFold.mode(s) == 'time';
    return Padding(
      padding: EdgeInsets.symmetric(horizontal: Tokens.space[2], vertical: Tokens.space[1]),
      child: GestureDetector(
        key: Key(resting ? 'quiet-fold-resting' : 'quiet-fold-row'),
        behavior: HitTestBehavior.opaque,
        onTap: resting ? rest : () => s.setOn(QuietFold.openKey, !open),
        onLongPress: rest,
        child: Container(
          height: Tokens.chatRowOf(context),
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[2]),
          decoration: BoxDecoration(color: p.searchFill, borderRadius: BorderRadius.circular(Tokens.radius[2])),
          child: Row(
            children: [
              SizedBox(
                width: resting ? _face : _face + _faceStep * (faces.length - 1).clamp(0, _faces - 1),
                height: _face + 4,
                child: resting
                    ? Center(child: Icon(Ic.moon, size: 24, color: p.secondaryLabel))
                    : Stack(
                        clipBehavior: Clip.none,
                        children: [
                          // The first chat on top, like a hand of cards.
                          for (var i = faces.length - 1; i >= 0; i--)
                            Positioned(
                              left: i * _faceStep - 2,
                              top: 0,
                              child: Container(
                                padding: const EdgeInsets.all(2),
                                decoration: BoxDecoration(color: p.searchFill, shape: BoxShape.circle),
                                child: Avatar(
                                  name: faces[i].name,
                                  size: _face,
                                  round: true,
                                  userId: faces[i].isDirect ? faces[i].peer : null,
                                  roomId: faces[i].roomId,
                                ),
                              ),
                            ),
                        ],
                      ),
              ),
              SizedBox(width: Tokens.space[2]),
              Expanded(
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      resting ? l.quietFoldRest : l.quietFoldRowTitle(folded.length),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Tokens.listName.style.copyWith(color: p.label),
                    ),
                    SizedBox(height: Tokens.nameToSub),
                    Text(
                      resting
                          ? l.quietFoldRestSub
                          : [if (timed) l.quietFoldUntil(Night.clock(QuietFold.to(s))), folded.map((c) => c.name).join(', ')].join(' · '),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Tokens.preview.style.copyWith(color: p.secondaryLabel),
                    ),
                  ],
                ),
              ),
              if (!resting) ...[
                ValueListenableBuilder<Map<String, MarkCounts>>(
                  valueListenable: ChatMarks.counts,
                  builder: (context, marks, _) => folded.any((c) => (marks[c.roomId]?.mentions ?? 0) > 0)
                      ? Padding(
                          padding: EdgeInsets.only(left: Tokens.space[1]),
                          child: const MarkDot(key: Key('quiet-fold-mention'), heart: false),
                        )
                      : const SizedBox.shrink(),
                ),
                if (unread > 0)
                  Padding(
                    padding: EdgeInsets.only(left: Tokens.space[1]),
                    child: UnreadBadge(count: unread, muted: true),
                  ),
                SizedBox(width: Tokens.space[1]),
                Icon(open ? Ic.caretUp : Ic.caretDown, size: 18, color: p.secondaryLabel),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

/// "항상" / "21:00–08:00" / "끔" for the settings row.
String quietFoldValue(L l, AppState s) {
  if (!QuietFold.on(s)) return l.stateOff;
  return QuietFold.mode(s) == 'time' ? '${Night.clock(QuietFold.from(s))}–${Night.clock(QuietFold.to(s))}' : l.quietFoldAlways;
}

/// Puts a chat in or out (long-press menu, chat info ⋯) and says so.
Future<void> toggleQuietFold(BuildContext context, ChatPreview c) async {
  final s = AppScope.read(context);
  final l = L.of(context);
  final inList = QuietFold.on(s) && QuietFold.covers(s, c);
  // The chat's row leaves the list right away: say it from the page.
  final page = ModalRoute.of(context)?.subtreeContext ?? context;
  await QuietFold.setRoom(s, c, !inList);
  // Putting one in also switches the list on (otherwise nothing happens).
  if (!inList && !QuietFold.on(s)) await s.setOn(QuietFold.onKey, true);
  if (page.mounted) showStoryToast(page, inList ? l.quietFoldRemoved(c.name) : l.quietFoldAdded(c.name));
}

class QuietFoldPage extends StatefulWidget {
  const QuietFoldPage({super.key});

  @override
  State<QuietFoldPage> createState() => _QuietFoldPageState();
}

class _QuietFoldPageState extends State<QuietFoldPage> {
  /// Which time row has its wheel open: 'from', 'to' or null.
  String? open;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = AppScope.of(context);
    final p = paletteOf(context);
    final on = QuietFold.on(s);
    final timed = QuietFold.mode(s) == 'time';
    final days = QuietFold.days(s);
    final locale = Localizations.localeOf(context).languageCode;
    // Monday 2026-11-23 .. Sunday 2026-11-29 give the weekday names.
    String dayName(int d) => DateFormat.E(locale).format(DateTime(2026, 11, 22 + d)).substring(0, locale == 'ko' ? 1 : 2);
    Widget check(bool v) => v ? Icon(Ic.check, color: p.accent, size: Tokens.listIconSmall) : const SizedBox.shrink();
    Widget timeRow(String which, String title, int minutes) => Column(
      children: [
        IosTile(
          key: Key('quiet-fold-$which'),
          title: Text(title),
          additionalInfo: Text(Night.clock(minutes), style: TextStyle(color: open == which ? p.accent : null)),
          onTap: () => setState(() => open = open == which ? null : which),
        ),
        if (open == which)
          SizedBox(
            height: Tokens.wheelHeight,
            child: CupertinoDatePicker(
              key: Key('quiet-fold-wheel-$which'),
              mode: CupertinoDatePickerMode.time,
              use24hFormat: true,
              minuteInterval: 5,
              initialDateTime: DateTime(2000, 1, 1, minutes ~/ 60, minutes % 60 - minutes % 5),
              onDateTimeChanged: (d) => s.setPref(which == 'from' ? QuietFold.fromKey : QuietFold.toKey, '${d.hour * 60 + d.minute}'),
            ),
          ),
      ],
    );
    final picked = s.chats.where((c) => QuietFold.rooms(s).contains(c.roomId) || QuietFold.kept(s).contains(c.roomId)).length;
    return SettingsScaffold(
      title: l.quietFold,
      children: [
        HeaderCard(color: Palette.tilePurple, icon: Ic.moon, title: l.quietFold, body: l.quietFoldInfo),
        group(context, footer: l.quietFoldFooter, [PrefSwitch(QuietFold.onKey, key: const Key('quiet-fold-switch'), title: l.quietFoldSwitch)]),
        if (on) ...[
          group(context, header: l.quietFoldWhen, footer: timed ? l.quietFoldTimeInfo : null, [
            IosTile(
              key: const Key('quiet-fold-always'),
              title: Text(l.quietFoldAlways),
              trailing: check(!timed),
              onTap: () => s.setPref(QuietFold.modeKey, 'always'),
            ),
            IosTile(key: const Key('quiet-fold-time'), title: Text(l.quietFoldTime), trailing: check(timed), onTap: () => s.setPref(QuietFold.modeKey, 'time')),
            if (timed) ...[
              timeRow('from', l.quietFoldFrom, QuietFold.from(s)),
              timeRow('to', l.quietFoldTo, QuietFold.to(s)),
              Padding(
                padding: EdgeInsets.symmetric(vertical: Tokens.space[2], horizontal: Tokens.space[3]),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    for (var d = 1; d <= 7; d++)
                      GestureDetector(
                        key: Key('quiet-fold-day-$d'),
                        onTap: () {
                          final set = days.split('').where((x) => x.isNotEmpty).toSet();
                          set.contains('$d') ? set.remove('$d') : set.add('$d');
                          s.setPref(QuietFold.daysKey, (set.toList()..sort()).join());
                        },
                        child: Container(
                          width: 36,
                          height: 36,
                          alignment: Alignment.center,
                          decoration: BoxDecoration(shape: BoxShape.circle, color: days.contains('$d') ? p.accent : p.incoming),
                          child: Text(dayName(d), style: Tokens.caption.style.copyWith(color: days.contains('$d') ? p.onAccent : p.label)),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ]),
          group(context, header: l.quietFoldWhat, footer: l.quietFoldWhatInfo, [
            PrefSwitch(
              QuietFold.mutedKey,
              key: const Key('quiet-fold-muted'),
              title: l.quietFoldMuted,
              fallback: true,
              color: Palette.tileOrange,
              icon: Ic.bellOff,
            ),
            PrefSwitch(QuietFold.groupsKey, key: const Key('quiet-fold-groups'), title: l.quietFoldGroups, color: Palette.tileBlue, icon: Ic.chats),
            PrefSwitch(
              QuietFold.channelsKey,
              key: const Key('quiet-fold-channels'),
              title: l.quietFoldChannels,
              fallback: true,
              color: Palette.tileTeal,
              icon: Ic.channel,
            ),
            NavRow(
              key: const Key('quiet-fold-pick-row'),
              color: Palette.tilePurple,
              icon: Ic.checkCircle,
              title: l.quietFoldPick,
              value: picked > 0 ? l.quietFoldPicked(picked) : null,
              page: (_) => const QuietFoldPickPage(),
            ),
          ]),
          group(context, footer: l.quietFoldMentionInfo, [
            PrefSwitch(QuietFold.mentionOutKey, key: const Key('quiet-fold-mention-out'), title: l.quietFoldMention, color: p.tileGreen, icon: Ic.at),
          ]),
        ],
      ],
    );
  }
}

/// 대화 하나씩 고르기: every chat with a round tick; ticked = folds.
/// Under each name, why (its kind, picked by me, kept out by me).
class QuietFoldPickPage extends StatefulWidget {
  const QuietFoldPickPage({super.key});

  @override
  State<QuietFoldPickPage> createState() => _QuietFoldPickPageState();
}

class _QuietFoldPickPageState extends State<QuietFoldPickPage> {
  String q = '';

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = AppScope.of(context);
    final p = paletteOf(context);
    final rooms = QuietFold.rooms(s), kept = QuietFold.kept(s);
    final chats = [
      for (final c in s.chats)
        if (!c.archived && c.roomId != s.savedRoomId && !s.isRequest(c.roomId) && !s.on(hiddenKey(c.roomId)) && (q.isEmpty || c.name.toLowerCase().contains(q)))
          c,
    ];
    String why(ChatPreview c) {
      if (rooms.contains(c.roomId)) return l.quietFoldWhyPicked;
      if (kept.contains(c.roomId)) return l.quietFoldWhyKept;
      if (!QuietFold.byKind(s, c)) return '';
      if (c.pinned) return l.quietFoldWhyPinned;
      if (QuietFold.muted(s) && c.muted) return l.quietFoldWhyMuted;
      return c.isChannel ? l.quietFoldWhyChannel : l.quietFoldWhyGroup;
    }

    return SettingsScaffold(
      title: l.quietFoldPick,
      children: [
        Padding(
          padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[1], Tokens.space[3], 0),
          child: CupertinoSearchTextField(
            key: const Key('quiet-fold-search'),
            prefixIcon: const Icon(Ic.search),
            suffixIcon: const Icon(Ic.clear),
            placeholder: l.quietFoldSearch,
            onChanged: (v) => setState(() => q = v.trim().toLowerCase()),
          ),
        ),
        group(context, footer: l.quietFoldPickInfo, [
          for (final c in chats)
            IosTile(
              key: Key('quiet-fold-pick-${c.roomId}'),
              leadingSize: 40,
              leading: Avatar(name: c.name, size: 40, squircle: !c.isDirect, channel: c.isChannel, userId: c.isDirect ? c.peer : null, roomId: c.roomId),
              title: Text(c.name, maxLines: 1, overflow: TextOverflow.ellipsis),
              subtitle: why(c).isEmpty ? null : Text(why(c)),
              trailing: Icon(QuietFold.covers(s, c) ? Ic.picked : Ic.circle, size: 24, color: QuietFold.covers(s, c) ? p.accent : p.tertiaryLabel),
              onTap: () => QuietFold.setRoom(s, c, !QuietFold.covers(s, c)),
            ),
        ]),
      ],
    );
  }
}

/// Opens the settings page (from the row's tips or elsewhere).
Future<void> openQuietFoldPage(BuildContext context) => Navigator.of(context).push(IosPageRoute<void>(builder: (_) => const QuietFoldPage()));
