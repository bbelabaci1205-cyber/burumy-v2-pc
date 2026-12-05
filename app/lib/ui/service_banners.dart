// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Two rows on top of the chat list from the operator (admin page, Eric
// 2026-12-04): "계정이 정지됐어요" (tap = why + 이의신청) when my account is
// paused, and the one notice every app shows (점검 안내 / 알림). Asked when
// the list opens and every 15 minutes; nothing about me is sent for the
// notice (same answer for everyone).
import 'dart:async';

import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'appeal_page.dart';
import 'common.dart';
import 'ios_route.dart';
import '../design/icons.dart';

class ServiceBanners extends StatefulWidget {
  const ServiceBanners({super.key});

  @override
  State<ServiceBanners> createState() => _ServiceBannersState();
}

class _ServiceBannersState extends State<ServiceBanners> {
  Suspension? paused;
  ServiceNotice? notice;
  Timer? every;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => load());
    every = Timer.periodic(const Duration(minutes: 15), (_) => load());
  }

  @override
  void dispose() {
    every?.cancel();
    super.dispose();
  }

  Future<void> load() async {
    if (!mounted) return;
    final b = AppScope.read(context).backend;
    final s = await b.suspension();
    final n = await b.serviceNotice();
    if (mounted) {
      setState(() {
        paused = s?.suspended == true ? s : null;
        notice = n;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final app = AppScope.of(context);
    final n = notice;
    // A notice closed once stays closed until its words change.
    final noticeOn = n != null && app.pref('service_notice_closed', '') != n.text.hashCode.toString();
    if (paused == null && !noticeOn) return const SizedBox.shrink();
    final l = L.of(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (paused != null)
          _Row(
            key: const Key('paused-banner'),
            icon: Ic.warningOctagon,
            tint: CupertinoColors.systemRed,
            title: l.pausedBannerTitle,
            body: l.pausedBannerSub,
            onTap: () async {
              await Navigator.of(context).push(IosPageRoute(builder: (_) => const AppealPage()));
              load();
            },
          ),
        if (noticeOn)
          _Row(
            key: const Key('service-notice'),
            icon: n.maintenance ? Ic.wrench : Ic.info,
            tint: n.maintenance ? CupertinoColors.systemOrange : CupertinoColors.systemBlue,
            title: n.maintenance ? l.noticeMaint : l.noticeInfo,
            body: n.text,
            onClose: () => app.setPref('service_notice_closed', n.text.hashCode.toString()),
          ),
      ],
    );
  }
}

class _Row extends StatelessWidget {
  const _Row({super.key, required this.icon, required this.tint, required this.title, required this.body, this.onTap, this.onClose});
  final IconData icon;
  final Color tint;
  final String title, body;
  final VoidCallback? onTap, onClose;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return Padding(
      padding: EdgeInsets.fromLTRB(Tokens.space[3], 0, Tokens.space[3], Tokens.space[1]),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Container(
          padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[2], onClose == null ? Tokens.space[3] : 0, Tokens.space[2]),
          decoration: BoxDecoration(color: p.card, borderRadius: BorderRadius.circular(Tokens.radius[2])),
          child: Row(
            children: [
              Icon(icon, size: 22, color: tint),
              SizedBox(width: Tokens.space[2]),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(title, maxLines: 1, overflow: TextOverflow.ellipsis, style: Tokens.preview.style.copyWith(color: p.label, fontWeight: Tokens.semi)),
                    Text(body, maxLines: 3, overflow: TextOverflow.ellipsis, style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
                  ],
                ),
              ),
              if (onClose != null)
                CupertinoButton(
                  key: const Key('service-notice-close'),
                  padding: EdgeInsets.zero,
                  minimumSize: const Size(44, 44),
                  onPressed: onClose,
                  child: Icon(Ic.close, size: Tokens.listIcon - 4, color: p.secondaryLabel),
                )
              else
                Icon(Ic.caretRight, size: 16, color: p.tertiaryLabel),
            ],
          ),
        ),
      ),
    );
  }
}
