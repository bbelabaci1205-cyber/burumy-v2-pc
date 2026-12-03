// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 이 PC 지키기 (PC 보안 3번, Eric 2026-12-03): on a Windows PC the store
// key is kept by Windows under the Windows sign-in, so a PC without a PIN
// or disk encryption keeps chats only as safe as an unlocked door. Shown
// once on the first start on Windows, and always in
// 설정 > 개인정보 및 보안 > 이 PC 지키기. Also a row in the chat list right
// under 저장한 메시지 (Eric 12-03: "대화창에 저장된메시지처럼 하나"), until
// hidden by holding it or with the switch on the page.
import 'dart:async';

import 'package:flutter/cupertino.dart';
import 'package:flutter/services.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform, kIsWeb, TargetPlatform, visibleForTesting;
import 'package:url_launcher/url_launcher.dart';

import '../core/app_state.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'app_lock_page.dart';
import 'chat_row_actions.dart' show showInfoBanner;
import 'common.dart' show paletteOf;
import 'ios_route.dart';
import 'settings_kit.dart';
import 'wide.dart';

class PcSafety {
  const PcSafety._();

  /// Synced setting: the page was shown once already.
  static const shownPref = 'pc_safety_shown';

  /// Tests and the web preview check: act as if this were Windows.
  @visibleForTesting
  static bool debugWindows = false;

  static bool get here => debugWindows || (!kIsWeb && defaultTargetPlatform == TargetPlatform.windows);

  /// The chat list row's id (never a real room).
  static const rowId = 'pcsafety:';

  /// The row is in the chat list (on by default on a PC).
  static const rowPref = 'pc_safety_row';

  static bool listed(AppState s) => here && s.on(rowPref, fallback: true);

  static Future<void> open(BuildContext context) => paneNav(context).push(IosPageRoute<void>(builder: (_) => const PcSafetyPage()));

  /// First start on this PC: open the page once.
  static Future<void> maybeShow(BuildContext context) async {
    if (!here) return;
    final s = AppScope.read(context);
    if (s.on(shownPref)) return;
    await s.setOn(shownPref, true);
    if (!context.mounted) return;
    await Navigator.of(context).push(IosPageRoute(builder: (_) => const PcSafetyPage()));
  }

  /// Windows' own settings pages.
  static Future<void> openWindows(String page) async {
    try {
      await launchUrl(Uri.parse('ms-settings:$page'));
    } catch (_) {}
  }
}

class PcSafetyPage extends StatelessWidget {
  const PcSafetyPage({super.key});

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return SettingsScaffold(
      title: l.pcSafetyTitle,
      children: [
        HeaderCard(color: Palette.tileBlue, icon: CupertinoIcons.desktopcomputer, title: l.pcSafetyTitle, body: l.pcSafetyBody),
        group(context, footer: l.pcSafetyFooter, [
          NavRow(
            key: const Key('pc-safety-pin'),
            color: Palette.tileOrange,
            icon: CupertinoIcons.lock_fill,
            title: l.pcSafetyPin,
            subtitle: l.pcSafetyPinWhy,
            onTap: () => PcSafety.openWindows('signinoptions'),
          ),
          NavRow(
            key: const Key('pc-safety-disk'),
            color: Palette.tileIndigo,
            icon: CupertinoIcons.shield_lefthalf_fill,
            title: l.pcSafetyDisk,
            subtitle: l.pcSafetyDiskWhy,
            onTap: () => PcSafety.openWindows('deviceencryption'),
          ),
          NavRow(
            key: const Key('pc-safety-lock'),
            color: Palette.tilePurple,
            icon: CupertinoIcons.lock_shield_fill,
            title: l.appLock,
            subtitle: l.pcSafetyLockWhy,
            onTap: () => Navigator.of(context).push(IosPageRoute(builder: (_) => const AppLockPage())),
          ),
          NavRow(
            key: const Key('pc-safety-notify'),
            color: Palette.tileRed,
            icon: CupertinoIcons.bell_slash_fill,
            title: l.pcSafetyNotify,
            subtitle: l.pcSafetyNotifyWhy,
            onTap: () => PcSafety.openWindows('notifications'),
          ),
          NavRow(
            key: const Key('pc-safety-clip'),
            color: Palette.tileTeal,
            icon: CupertinoIcons.doc_on_clipboard_fill,
            title: l.pcSafetyClip,
            subtitle: l.pcSafetyClipWhy,
            onTap: () => PcSafety.openWindows('clipboard'),
          ),
        ]),
        group(context, [
          PrefSwitch(
            PcSafety.rowPref,
            key: const Key('pc-safety-row-switch'),
            title: l.pcSafetyRowSwitch,
            fallback: true,
            color: Palette.tileBlue,
            icon: CupertinoIcons.list_bullet,
          ),
        ]),
      ],
    );
  }
}

/// The chat list row: like 저장한 메시지, one tap opens the page.
class PcSafetyRow extends StatelessWidget {
  const PcSafetyRow({super.key});

  Future<void> hold(BuildContext context) async {
    final s = AppScope.read(context);
    final l = L.of(context);
    unawaited(HapticFeedback.mediumImpact());
    final pick = await showCupertinoModalPopup<String>(
      useRootNavigator: !Wide.on,
      context: context,
      builder: (c) => CupertinoActionSheet(
        title: Text(l.pcSafetyTitle),
        actions: [
          CupertinoActionSheetAction(
            key: const Key('pc-safety-row-hide'),
            isDestructiveAction: true,
            onPressed: () => Navigator.pop(c, 'hide'),
            child: Text(l.aiFriendHide),
          ),
        ],
        cancelButton: CupertinoActionSheetAction(onPressed: () => Navigator.pop(c), child: Text(l.cancel)),
      ),
    );
    if (pick != 'hide') return;
    await s.setOn(PcSafety.rowPref, false);
    if (context.mounted) showInfoBanner(context, l.pcSafetyTitle, l.pcSafetyRowHidden, icon: CupertinoIcons.desktopcomputer);
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    return GestureDetector(
      key: const Key('pc-safety-chat-row'),
      behavior: HitTestBehavior.opaque,
      onTap: () => PcSafety.open(context),
      onLongPress: () => hold(context),
      child: Container(
        height: Tokens.chatRow,
        padding: EdgeInsets.symmetric(horizontal: Tokens.space[3]),
        child: Row(
          children: [
            Container(
              width: Tokens.chatAvatar,
              height: Tokens.chatAvatar,
              decoration: const BoxDecoration(
                shape: BoxShape.circle,
                gradient: LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Color(0xFF5AC8FA), Palette.tileBlue]),
              ),
              child: Icon(CupertinoIcons.desktopcomputer, color: const Color(0xFFFFFFFF), size: Tokens.chatAvatar * 0.46),
            ),
            SizedBox(width: Tokens.space[2]),
            Expanded(
              child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(l.pcSafetyTitle, maxLines: 1, style: Tokens.listName.style.copyWith(color: p.label)),
                  SizedBox(height: Tokens.nameToSub),
                  SizedBox(
                    height: Tokens.preview.lineHeight * 2,
                    child: Text(
                      l.pcSafetyRowPreview,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: Tokens.preview.style.copyWith(color: p.secondaryLabel),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
