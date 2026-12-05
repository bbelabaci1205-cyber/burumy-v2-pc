// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 대화 백업 (Eric 2026-12-03): optional, off at first, kept sealed on our
// own server only (never iCloud or Google Drive). Opened only with the
// 대화 복구 키 or my log-in password, on a new phone after every old one
// is gone. Disappearing messages and 한 번만 보기 photos are never kept.
import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'common.dart';
import 'ios.dart';
import 'settings_kit.dart';
import 'settings_page.dart';
import '../design/icons.dart';

class ChatBackupPage extends StatefulWidget {
  const ChatBackupPage({super.key});
  @override
  State<ChatBackupPage> createState() => _ChatBackupPageState();
}

class _ChatBackupPageState extends State<ChatBackupPage> {
  /// [on, this phone, last (s), chats, pieces]; empty = not on this server.
  List<int>? info;
  bool key = false;
  bool busy = false;
  String? error;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (info == null) load();
  }

  Future<void> load() async {
    final b = AppScope.of(context).backend;
    final i = await b.historyBackup().catchError((_) => <int>[]);
    final k = await b.hasRecovery().catchError((_) => false);
    if (mounted) {
      setState(() {
        info = i;
        key = k;
      });
    }
  }

  bool get on => (info?.length ?? 0) >= 5 && info![0] == 1;

  Future<void> run(Future<void> Function() f, String failed) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await f();
    } catch (_) {
      if (mounted) setState(() => error = failed);
    }
    if (mounted) setState(() => busy = false);
    await load();
  }

  String last(L l) {
    final at = info![2];
    if (at == 0) return l.chatBackupNever;
    return shortTime(context, DateTime.fromMillisecondsSinceEpoch(at * 1000));
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final b = AppScope.of(context).backend;
    return SettingsScaffold(
      title: l.chatBackup,
      children: [
        HeaderCard(color: p.tileGreen, icon: Ic.cloudUpload, title: l.chatBackup, body: l.chatBackupAbout),
        if (info == null)
          const Padding(padding: EdgeInsets.all(24), child: Center(child: CupertinoActivityIndicator()))
        else ...[
          if (info!.isNotEmpty)
            group(
              context,
              footer: error ?? (on ? l.chatBackupOnFooter : l.chatBackupOffFooter),
              error: error != null,
              [
                IosTile(
                  key: const Key('chat-backup-switch'),
                  title: Text(l.chatBackupSwitch),
                  subtitle: Text(l.chatBackupSwitchDesc, maxLines: 2, style: Tokens.caption.style),
                  trailing: busy
                      ? const CupertinoActivityIndicator()
                      : IosSwitch(
                          key: const Key('chat-backup-toggle'),
                          value: on,
                          activeTrackColor: p.accent,
                          onChanged: (v) => run(() => b.setHistoryBackup(v), l.chatBackupNeedsKey),
                        ),
                ),
                if (on) ...[
                  IosTile(
                    key: const Key('chat-backup-last'),
                    title: Text(l.chatBackupLast),
                    additionalInfo: Text(info![1] == 1 ? last(l) : l.chatBackupOtherPhone),
                  ),
                  if (info![1] == 1)
                    IosTile(
                      key: const Key('chat-backup-now'),
                      title: Text(l.chatBackupNow, style: TextStyle(color: p.accent)),
                      onTap: busy ? null : () => run(() async => await b.historyBackupNow(), l.chatBackupFailed),
                    ),
                ],
              ],
            ),
          group(context, header: l.recoveryKeyTitle, footer: l.recoveryKeyBody, [
            NavRow(
              key: const Key('make-key'),
              title: l.makeRecoveryKey,
              value: key ? l.recoveryOn : null,
              onTap: () async {
                await SettingsPage.showKey(context);
                await load();
              },
            ),
            NavRow(key: const Key('enter-key'), title: l.enterRecoveryKey, onTap: () => SettingsPage.enterKey(context)),
          ]),
        ],
      ],
    );
  }
}
