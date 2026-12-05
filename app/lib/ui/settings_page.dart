// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Settings tab (iPhone Settings look, Telegram layout): big profile at the
// top, then cards that open the sub-pages in settings_pages.dart.
import 'feedback_page.dart';

import 'package:flutter/cupertino.dart';
import 'package:flutter/services.dart';

import '../core/features.dart';
import '../ui/emoji_status.dart' show StatusMark, openEmojiStatus;
import '../brand/brand.dart';
import '../core/app_state.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'accounts_ui.dart';
import 'chat_page.dart';
import 'common.dart';
import 'trust_ui.dart';
import 'ios.dart';
import 'glass.dart';
import 'profile_page.dart';
import 'my_profile_page.dart' show MyProfileViewPage;
import 'recovery_page.dart';
import 'chat_links.dart' show chatLinksRow;
import 'settings_kit.dart';
import 'look_pages.dart' show powerLabel;
import 'settings_more.dart';
import 'settings_notify.dart';
import 'settings_pages.dart';
import 'settings_search.dart';
import 'chat_backup_page.dart';
import 'folders_page.dart';
import 'my_plans_page.dart';
import 'ios_route.dart';
import 'wide.dart';
import '../design/icons.dart';

class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key});

  static Future<void> showKey(BuildContext context) async {
    final l = L.of(context);
    final key = await AppScope.of(context).backend.makeRecoveryKey();
    if (!context.mounted) return;
    await showCupertinoDialog<void>(
      useRootNavigator: !Wide.on,
      context: context,
      builder: (c) => CupertinoAlertDialog(
        title: Text(l.recoveryKeyTitle),
        content: Column(
          children: [
            SizedBox(height: Tokens.space[1]),
            Text(l.recoveryKeyBody),
            SizedBox(height: Tokens.space[2]),
            Text(key, key: const Key('recovery-key-text'), style: Tokens.body.style),
          ],
        ),
        actions: [
          CupertinoDialogAction(
            onPressed: () => Clipboard.setData(ClipboardData(text: key)),
            child: Text(l.copied),
          ),
          CupertinoDialogAction(onPressed: () => Navigator.pop(c), child: Text(l.done)),
        ],
      ),
    );
  }

  static Future<void> enterKey(BuildContext context) => Navigator.of(context).push(IosPageRoute(fullscreenDialog: true, builder: (_) => const RecoveryPage()));

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  String? name;
  List<int>? photo;
  bool? backupOn;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (name == null) load();
  }

  Future<void> load() async {
    final b = AppScope.of(context).backend;
    final n = await b.myName().catchError((_) => '');
    final ph = AppScope.of(context).myOwnPhoto ?? await b.myPhoto().catchError((_) => null);
    // New engine: the 대화 백업 switch; old one: the recovery key.
    final hb = await b.historyBackup().catchError((_) => <int>[]);
    final bk = hb.isNotEmpty ? hb[0] == 1 : await b.hasRecovery().catchError((_) => false);
    if (mounted) {
      setState(() {
        name = n;
        photo = ph;
        backupOn = bk;
      });
    }
  }

  Future<void> editProfile() async {
    await Navigator.of(context).push(IosPageRoute(builder: (_) => const ProfilePage()));
    await load();
  }

  Future<void> openSaved() async {
    final s = AppScope.of(context);
    final l = L.of(context);
    final id = await s.openSaved();
    if (!mounted) return;
    await Navigator.of(context).push(
      IosPageRoute(
        builder: (_) => ChatPage(roomId: id, title: l.savedMessages),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = AppScope.of(context);
    final p = paletteOf(context);
    final lang = s.locale?.languageCode;
    void go(Widget page) => Navigator.of(context).push(IosPageRoute(builder: (_) => page));
    NavRow row(String key, Color c, IconData icon, String title, {String? value, WidgetBuilder? page, VoidCallback? onTap}) =>
        NavRow(key: Key(key), color: c, icon: icon, title: title, value: value, page: page, onTap: onTap);
    // Layout = Burumy (big photo on top, cards in Burumy's order);
    // the details (glass bar, 26pt cards, 52pt rows, tiles) = iOS 27.
    return CupertinoPageScaffold(
      backgroundColor: p.background,
      navigationBar: GlassTopBar(
        tint: p.background,
        title: l.tabSettings,
        leading: [GlassCircle(key: const Key('my-qr'), onTap: () => go(const MyQrPage()), child: GlassCircle.icon(context, Ic.qrCode))],
        trailing: [GlassPill(key: const Key('settings-edit'), text: l.editShort, onTap: editProfile)],
      ),
      child: ListView(
        key: const Key('settings-list'),
        padding: EdgeInsets.only(top: MediaQuery.paddingOf(context).top + GlassTopBar.height, bottom: FloatingTabBar.room(context)),
        children: [
          // 설정 검색 (Eric 2026-12-05).
          const SettingsSearchBox(),
          GestureDetector(
            key: const Key('my-profile'),
            // 내 프로필 (tip 445): first how others see me; 편집 stays top right.
            onTap: Features.profile
                ? () async {
                    await Navigator.of(context).push(IosPageRoute(builder: (_) => const MyProfileViewPage()));
                    await load();
                  }
                : editProfile,
            behavior: HitTestBehavior.opaque,
            child: Column(
              children: [
                PhotoAvatar(name: name ?? '', bytes: photo, size: 94),
                const SizedBox(height: 10),
                Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    Flexible(
                      child: Text(
                        name ?? '',
                        key: const Key('my-name'),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Tokens.screenTitle.style.copyWith(color: p.label),
                      ),
                    ),
                    TrustMark(user: s.backend.userId ?? '', name: name ?? '', size: 22),
                    // 이모지 상태 (tip 359): tap to set or change mine.
                    if (Features.emojiStickers)
                      StatusMark(key: const Key('my-status'), user: s.backend.userId ?? '', size: 22, onTap: () => openEmojiStatus(context)),
                  ],
                ),
                const SizedBox(height: 2),
                Text(displayId(s.backend.userId ?? ''), style: Tokens.body.style.copyWith(color: p.secondaryLabel)),
              ],
            ),
          ),
          SizedBox(height: Tokens.space[2]),
          // Other accounts on this phone + "계정 추가" (Telegram iOS).
          const AccountsSection(),
          const SecurityCheckCard(),
          // 5 묶음 (Eric 2026-12-05): 내 것 · 대화 · 보안 · 디자인 · 도움, each
          // with a small grey title. Rulebook D-5 / 10-1: colours by meaning,
          // never the same colour on neighbouring rows of one card.
          group(context, header: l.settingsGroupMine, [
            row('saved-row', p.tileGreen, Ic.bookmark, l.savedMessages, onTap: openSaved),
            // 내 일정: plans from every chat, kept on this phone.
            row('plans-row', Palette.tileRed, Ic.calendar, l.myPlans, page: (_) => const MyPlansPage()),
            // 대화 링크 (tip 438): links that open a chat with me, words ready.
            if (Features.shareLinks) chatLinksRow(context),
          ]),
          group(context, header: l.settingsGroupChats, [
            row('chats-row', p.tileGreen, Ic.chat, l.settingsChatsPage, page: (_) => const ChatSettingsPage()),
            row('folders-row', Palette.tileOrange, Ic.folder, l.chatFolders, page: (_) => const FoldersPage()),
            row('notify-row', Palette.tileRed, Ic.bell, l.settingsNotifications, page: (_) => const NotificationsPage()),
            row(
              'backup-row',
              Palette.tileBlue,
              Ic.cloudUpload,
              l.chatBackup,
              value: backupOn == null ? null : (backupOn! ? l.stateOn : l.stateOff),
              onTap: () async {
                await Navigator.of(context).push(IosPageRoute(builder: (_) => const ChatBackupPage()));
                await load();
              },
            ),
            row('data-row', Palette.tileIndigo, Ic.chartPie, l.dataStorage, page: (_) => const DataPage()),
          ]),
          group(context, header: l.settingsGroupSecurity, [
            row('privacy-row', Palette.tileBlue, Ic.shieldCheck, l.settingsPrivacy, page: (_) => const PrivacyPage()),
            row('devices-row', p.tileBlack, Ic.laptop, l.devicesLinked, page: (_) => const DevicesPage()),
            row('account-row', Palette.tileGrey, Ic.contactsOn, l.accountManage, page: (_) => const AccountPage()),
          ]),
          group(context, header: l.settingsGroupDesign, [
            row('look-row', Palette.tileCyan, Ic.brush, l.settingsAppearance, page: (_) => const AppearancePage()),
            row(
              'language-row',
              Palette.tileGrey,
              Ic.globe,
              l.settingsLanguage,
              value: switch (lang) {
                'ko' => l.languageKo,
                'en' => l.languageEn,
                _ => l.languageAuto,
              },
              onTap: () => go(const LanguagePage()),
            ),
            row(
              'power-row',
              Palette.tileOrange,
              Ic.batteryLow,
              l.powerSaving,
              value: powerLabel(l, s.powerBelow),
              page: (_) => const PowerSavingPage(),
            ),
          ]),
          group(context, header: l.settingsGroupHelp, [
            row('tour-row', Palette.tileYellow, Ic.lightbulb, l.featureTour, page: (_) => const FeatureTourPage()),
            row('faq-row', Palette.tileTeal, Ic.help, l.faq, page: (_) => const FaqPage()),
            if (Features.tipsD1) row('feedback-row', Palette.tilePurple, Ic.bug, l.feedbackTitle, page: (_) => const FeedbackPage()),
            // 사칭 막기: public figures, companies and big channels apply here.
            row('badge-row', Palette.tileBlue, Ic.verified, l.badgeApplyRow, page: (_) => const BadgeApplyPage()),
            row('about-row', Palette.tileGrey, Ic.info, l.aboutApp, page: (_) => const AboutPage()),
          ]),
          group(context, [
            IosTile(
              key: const Key('logout'),
              leading: iconTile(Palette.tileRed, Ic.openOut),
              title: Text(l.logOut, style: const TextStyle(color: Palette.tileRed)),
              onTap: s.logout,
            ),
          ]),
          SizedBox(height: Tokens.space[2]),
          Center(
            child: Text('${Brand.nameEn} v2', style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
          ),
        ],
      ),
    );
  }
}

class StreakSwitchTile extends StatefulWidget {
  const StreakSwitchTile({super.key});
  @override
  State<StreakSwitchTile> createState() => _StreakSwitchTileState();
}

class _StreakSwitchTileState extends State<StreakSwitchTile> {
  bool? on;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (on == null) {
      AppScope.of(context).backend.streaksEnabled().then((v) {
        if (mounted) setState(() => on = v);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = AppScope.of(context);
    return IosTile(
      leading: iconTile(Palette.tileOrange, Ic.flame),
      title: Text(l.streaks),
      subtitle: Text(l.streaksDesc, maxLines: 2, style: Tokens.caption.style),
      trailing: IosSwitch(
        key: const Key('streak-switch'),
        value: on ?? true,
        activeTrackColor: paletteOf(context).accent,
        onChanged: (v) async {
          setState(() => on = v);
          await s.backend.setStreaksEnabled(v);
          await s.refresh();
        },
      ),
    );
  }
}

class LinkPreviewSwitchTile extends StatefulWidget {
  const LinkPreviewSwitchTile({super.key});
  @override
  State<LinkPreviewSwitchTile> createState() => _LinkPreviewSwitchTileState();
}

class _LinkPreviewSwitchTileState extends State<LinkPreviewSwitchTile> {
  bool? on;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (on == null) {
      AppScope.of(context).backend.linkPreviewsEnabled().then((v) {
        if (mounted) setState(() => on = v);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = AppScope.of(context);
    return IosTile(
      leading: iconTile(Palette.tileBlue, Ic.link),
      title: Text(l.linkPreviews),
      subtitle: Text(l.linkPreviewsDesc, maxLines: 2, style: Tokens.caption.style),
      trailing: IosSwitch(
        key: const Key('link-preview-switch'),
        value: on ?? true,
        activeTrackColor: paletteOf(context).accent,
        onChanged: (v) async {
          setState(() => on = v);
          await s.backend.setLinkPreviewsEnabled(v);
        },
      ),
    );
  }
}

/// Notifications say only "new message" (no chat name, no text).
class NoticeTextSwitchTile extends StatefulWidget {
  const NoticeTextSwitchTile({super.key});
  @override
  State<NoticeTextSwitchTile> createState() => _NoticeTextSwitchTileState();
}

class _NoticeTextSwitchTileState extends State<NoticeTextSwitchTile> {
  bool? on;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (on == null) {
      AppScope.of(context).backend.noticeTextHidden().then((v) {
        if (mounted) setState(() => on = v);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = AppScope.of(context);
    return IosTile(
      leading: iconTile(Palette.tileRed, Ic.bellOff),
      title: Text(l.noticeTextHidden),
      subtitle: Text(l.noticeTextHiddenDesc, maxLines: 2, style: Tokens.caption.style),
      trailing: IosSwitch(
        key: const Key('notice-text-switch'),
        value: on ?? false,
        activeTrackColor: paletteOf(context).accent,
        onChanged: (v) async {
          setState(() => on = v);
          await s.backend.setNoticeTextHidden(v);
        },
      ),
    );
  }
}

/// A call coming in while I talk: call waiting (default), missed, or busy.
class CallWaitingTile extends StatefulWidget {
  const CallWaitingTile({super.key});
  @override
  State<CallWaitingTile> createState() => _CallWaitingTileState();
}

class _CallWaitingTileState extends State<CallWaitingTile> {
  String? mode;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (mode == null) {
      AppScope.of(context).backend.callWaiting().then((v) {
        if (mounted) setState(() => mode = v);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = AppScope.of(context);
    String label(String m) => switch (m) {
      'missed' => l.callWaitingMissed,
      'busy' => l.callWaitingBusy,
      _ => l.callWaitingWait,
    };
    return IosTile(
      key: const Key('call-waiting-tile'),
      leading: iconTile(paletteOf(context).tileGreen, Ic.phoneOn),
      title: Text(l.callWaitingTitle),
      additionalInfo: Text(label(mode ?? 'wait')),
      trailing: const IosChevron(),
      onTap: () => showCupertinoModalPopup<void>(
        useRootNavigator: !Wide.on,
        context: context,
        builder: (c) => IosActionSheet(
          title: Text(l.callWaitingTitle),
          actions: [
            for (final m in const ['wait', 'missed', 'busy'])
              CupertinoActionSheetAction(
                key: Key('call-waiting-$m'),
                onPressed: () async {
                  Navigator.pop(c);
                  setState(() => mode = m);
                  await s.backend.setCallWaiting(m);
                },
                child: Text(label(m)),
              ),
          ],
          cancelButton: CupertinoActionSheetAction(onPressed: () => Navigator.pop(c), child: Text(l.cancel)),
        ),
      ),
    );
  }
}
