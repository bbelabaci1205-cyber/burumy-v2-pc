// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// More Settings pieces: the security check card and page, account,
// FAQ, feature tour and About (iOS 27 Settings look).
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../brand/brand.dart';
import '../brand/mark.dart';
import '../core/app_state.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'common.dart';
import 'ios.dart';
import 'ios_route.dart';
import 'settings_kit.dart';
import 'qr_page.dart';
export 'qr_page.dart' show QrPainter, userLink;
import 'settings_page.dart';
import 'settings_pages.dart';
import '../core/licenses.dart';
import '../core/features.dart';
import '../core/share_in.dart';
import '../design/icons.dart';

const appVersion = '1.0.0';

/// What the security check looks at: (recovery key made, this device confirmed).
Future<(bool, bool)> securityState(AppState s) async {
  final r = await s.backend.hasRecovery().catchError((_) => false);
  final d = await s.backend.thisDeviceVerified().catchError((_) => false);
  return (r, d);
}

/// The ring + "Security check 1/2" card under my account card.
class SecurityCheckCard extends StatefulWidget {
  const SecurityCheckCard({super.key});
  @override
  State<SecurityCheckCard> createState() => _SecurityCheckCardState();
}

class _SecurityCheckCardState extends State<SecurityCheckCard> {
  (bool, bool)? state;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (state == null) load();
  }

  Future<void> load() async {
    final v = await securityState(AppScope.of(context));
    if (mounted) setState(() => state = v);
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final st = state ?? (false, false);
    final done = (st.$1 ? 1 : 0) + (st.$2 ? 1 : 0);
    final all = done == 2;
    final ring = all ? p.tileGreen : Palette.tileOrange;
    return IosSection(
      children: [
        GestureDetector(
          key: const Key('security-check'),
          behavior: HitTestBehavior.opaque,
          onTap: () async {
            await Navigator.of(context).push(IosPageRoute(builder: (_) => const SecurityCheckPage()));
            await load();
          },
          child: Padding(
            padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: 14),
            child: Row(
              children: [
                SizedBox(
                  width: 40,
                  height: 40,
                  child: Stack(
                    alignment: Alignment.center,
                    children: [
                      CircularProgressRing(value: state == null ? 0 : done / 2, color: ring, track: p.separator),
                      Icon(all ? Ic.shieldCheck : Ic.shield, size: 20, color: ring),
                    ],
                  ),
                ),
                SizedBox(width: Tokens.space[3]),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        l.securityCheck(done, 2),
                        style: Tokens.body.style.copyWith(color: p.label, fontWeight: Tokens.semi),
                      ),
                      const SizedBox(height: 2),
                      Text(all ? l.securityAllDone : l.securityLeft(2 - done), maxLines: 2, style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
                    ],
                  ),
                ),
                const IosChevron(),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

/// A thin progress ring (no Material).
class CircularProgressRing extends StatelessWidget {
  const CircularProgressRing({super.key, required this.value, required this.color, required this.track});
  final double value;
  final Color color, track;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(end: value),
    duration: const Duration(milliseconds: 500),
    curve: Curves.easeOutCubic,
    builder: (_, v, _) => CustomPaint(size: const Size.square(40), painter: _Ring(v, color, track)),
  );
}

class _Ring extends CustomPainter {
  _Ring(this.v, this.color, this.track);
  final double v;
  final Color color, track;

  @override
  void paint(Canvas canvas, Size size) {
    final r = Rect.fromLTWH(2, 2, size.width - 4, size.height - 4);
    final base = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 3
      ..strokeCap = StrokeCap.round;
    canvas.drawArc(r, 0, 6.2832, false, base..color = track);
    if (v > 0) canvas.drawArc(r, -1.5708, 6.2832 * v, false, base..color = color);
  }

  @override
  bool shouldRepaint(_Ring o) => o.v != v || o.color != color || o.track != track;
}

class SecurityCheckPage extends StatefulWidget {
  const SecurityCheckPage({super.key});
  @override
  State<SecurityCheckPage> createState() => _SecurityCheckPageState();
}

class _SecurityCheckPageState extends State<SecurityCheckPage> {
  (bool, bool)? state;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (state == null) load();
  }

  Future<void> load() async {
    final v = await securityState(AppScope.of(context));
    if (mounted) setState(() => state = v);
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final st = state ?? (false, false);
    // Like iOS Safety Check: things still to do first (with a chevron), finished ones
    // below with a green check. The description gets the full row width.
    Widget row(String key, bool done, Color c, IconData icon, String title, String info, Future<void> Function() fix) => GestureDetector(
      key: Key(key),
      behavior: HitTestBehavior.opaque,
      onTap: done
          ? null
          : () async {
              await fix();
              await load();
            },
      child: Padding(
        // iOS two-line cell: 12 pt above and below, 2 pt between the title
        // and its description (Eric 2026-11-26 "여백이 많아 보인다").
        padding: IosTile.iconedPad.add(EdgeInsets.symmetric(vertical: Tokens.space[2])),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.center,
          children: [
            iconTile(c, icon),
            const SizedBox(width: IosTile.gap),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    title,
                    style: Tokens.body.style.copyWith(color: p.label, fontWeight: FontWeight.w500),
                  ),
                  const SizedBox(height: Tokens.subtitleGap),
                  Text(info, style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
                ],
              ),
            ),
            SizedBox(width: Tokens.space[2]),
            done ? Icon(Ic.picked, key: Key('$key-done'), size: 22, color: p.tileGreen) : const IosChevron(),
          ],
        ),
      ),
    );
    final items = [
      (
        st.$1,
        row(
          'check-recovery',
          st.$1,
          Palette.tileOrange,
          Ic.rotateRight,
          l.checkRecovery,
          l.checkRecoveryInfo,
          () => SettingsPage.showKey(context),
        ),
      ),
      (
        st.$2,
        row(
          'check-device',
          st.$2,
          Palette.tileBlue,
          Ic.phonePortrait,
          l.checkDevice,
          l.checkDeviceInfo,
          () => SettingsPage.enterKey(context),
        ),
      ),
    ];
    final todo = [
      for (final i in items)
        if (!i.$1) i.$2,
    ];
    final done = [
      for (final i in items)
        if (i.$1) i.$2,
    ];
    return SettingsScaffold(
      title: l.securityCheckTitle,
      children: [
        HeaderCard(
          color: todo.isEmpty ? p.tileGreen : Palette.tileOrange,
          icon: Ic.shieldCheck,
          title: l.securityCheckTitle,
          body: todo.isEmpty ? l.securityAllDone : l.securityCheckInfo,
        ),
        if (todo.isNotEmpty) group(context, header: l.checkSectionTodo, todo),
        if (done.isNotEmpty) group(context, header: l.checkDone, done),
      ],
    );
  }
}

/// Settings > Account: ID, password, devices, keys.
class AccountPage extends StatefulWidget {
  const AccountPage({super.key});
  @override
  State<AccountPage> createState() => _AccountPageState();
}

class _AccountPageState extends State<AccountPage> {
  bool copied = false;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final s = AppScope.of(context);
    final id = displayId(s.backend.userId ?? '');
    void open(Widget w) => Navigator.of(context).push(IosPageRoute(builder: (_) => w));
    return SettingsScaffold(
      title: l.accountManage,
      children: [
        HeaderCard(color: Palette.tileGrey, icon: Ic.contactsOn, title: l.accountManage, body: l.accountManageInfo),
        group(context, [
          IosTile(
            key: const Key('account-id'),
            leading: iconTile(Palette.tileBlue, Ic.at),
            title: Text(l.myId),
            additionalInfo: Text(copied ? l.copied : id),
            trailing: Icon(Ic.copy, size: 18, color: p.accent),
            onTap: () {
              Clipboard.setData(ClipboardData(text: id));
              setState(() => copied = true);
              Future.delayed(const Duration(seconds: 2), () {
                if (mounted) setState(() => copied = false);
              });
            },
          ),
        ]),
        group(context, [
          NavRow(color: Palette.tileOrange, icon: Ic.textAbc, title: l.changePassword, onTap: () => open(const ChangePasswordPage())),
          NavRow(color: p.tileBlack, icon: Ic.laptop, title: l.devices, onTap: () => open(const DevicesPage())),
          NavRow(color: p.tileGreen, icon: Ic.security, title: l.encryptionKeys, onTap: () => open(const KeysPage())),
        ]),
      ],
    );
  }
}

/// Settings > FAQ: questions that open in place.
class FaqPage extends StatefulWidget {
  const FaqPage({super.key});
  @override
  State<FaqPage> createState() => _FaqPageState();
}

class _FaqPageState extends State<FaqPage> {
  int? open;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final qa = [
      (l.faqQ1, l.faqA1),
      (l.faqQ2, l.faqA2),
      (l.faqQ3, l.faqA3),
      (l.faqQ4, l.faqA4),
      (l.faqQ5, l.faqA5),
      (l.faqQ6, l.faqA6),
      (l.faqQ7, l.faqA7),
      (l.faqQ8, l.faqA8),
    ];
    return SettingsScaffold(
      title: l.faq,
      children: [
        HeaderCard(color: Palette.tileTeal, icon: Ic.help, title: l.faq, body: l.faqHeaderInfo),
        group(context, [
          for (final (i, (q, a)) in qa.indexed)
            GestureDetector(
              key: Key('faq-$i'),
              behavior: HitTestBehavior.opaque,
              onTap: () => setState(() => open = open == i ? null : i),
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: 15),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        Expanded(
                          child: Text(q, style: Tokens.body.style.copyWith(color: p.label)),
                        ),
                        AnimatedRotation(
                          turns: open == i ? 0.25 : 0,
                          duration: const Duration(milliseconds: 200),
                          child: Icon(Ic.caretRight, size: 16, color: p.secondaryLabel),
                        ),
                      ],
                    ),
                    AnimatedSize(
                      duration: const Duration(milliseconds: 220),
                      curve: Curves.easeOutCubic,
                      alignment: Alignment.topLeft,
                      child: open == i
                          ? Padding(
                              padding: const EdgeInsets.only(top: 8),
                              child: Text(
                                a,
                                key: Key('faq-a-$i'),
                                style: Tokens.caption.style.copyWith(color: p.secondaryLabel, height: 1.45),
                              ),
                            )
                          : const SizedBox(width: double.infinity),
                    ),
                  ],
                ),
              ),
            ),
        ]),
      ],
    );
  }
}

/// Settings > What Burumy can do.
class FeatureTourPage extends StatelessWidget {
  const FeatureTourPage({super.key});

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final items = [
      (p.tileGreen, Ic.lock, l.tourE2e, l.tourE2eBody),
      (Palette.tileOrange, Ic.timer, l.tourTimer, l.tourTimerBody),
      (Palette.tilePurple, Ic.eyeSlash, l.tourOnce, l.tourOnceBody),
      (Palette.tileCyan, Ic.bubble, l.tourBubble, l.tourBubbleBody),
      (Palette.tileRed, Ic.flame, l.tourStreak, l.tourStreakBody),
      (Palette.tileBlue, Ic.group, l.tourGroups, l.tourGroupsBody),
      (Palette.tileIndigo, Ic.pickedSquare, l.tourTools, l.tourToolsBody),
      (Palette.tileTeal, Ic.location, l.tourLocation, l.tourLocationBody),
    ];
    return SettingsScaffold(
      title: l.featureTour,
      children: [
        HeaderCard(color: Palette.tileYellow, icon: Ic.lightbulb, title: l.featureTour, body: l.featureTourInfo),
        group(context, [
          for (final (c, icon, title, body) in items)
            IosTile(
              leading: iconTile(c, icon),
              title: Text(title),
              subtitle: Text(body, maxLines: 2, style: Tokens.caption.style),
            ),
        ]),
        // Look-only demo (moved here from Settings, Eric 2026-12-05): what
        // another app's share sheet would open.
        if (Features.shareLinks && ShareInbox.demo != null)
          group(context, [
            IosTile(
              key: const Key('share-in-demo'),
              leading: iconTile(Palette.tileTeal, Ic.saveDown),
              title: Text(l.shareInDemo),
              trailing: const IosChevron(),
              onTap: () => ShareInbox.waiting.value = [...ShareInbox.demo!],
            ),
          ]),
      ],
    );
  }
}

/// Settings > About: mark, name, version, licenses.
class AboutPage extends StatelessWidget {
  const AboutPage({super.key});

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    return SettingsScaffold(
      title: l.aboutApp,
      children: [
        SizedBox(height: Tokens.space[3]),
        Center(
          child: Container(
            width: 84,
            height: 84,
            decoration: ShapeDecoration(
              color: p.accent,
              shape: RoundedSuperellipseBorder(borderRadius: BorderRadius.circular(22)),
            ),
            alignment: Alignment.center,
            child: BurumyMark(color: p.onAccent, size: 52),
          ),
        ),
        SizedBox(height: Tokens.space[2]),
        Center(
          child: Text(l.appName, style: Tokens.cardTitle.style.copyWith(color: p.label)),
        ),
        const SizedBox(height: 4),
        Center(
          child: Text(
            l.appVersion(appVersion),
            key: const Key('about-version'),
            style: Tokens.caption.style.copyWith(color: p.secondaryLabel),
          ),
        ),
        Padding(
          padding: EdgeInsets.fromLTRB(Tokens.space[5], Tokens.space[3], Tokens.space[5], Tokens.space[1]),
          child: Text(
            l.aboutInfo,
            textAlign: TextAlign.center,
            style: Tokens.caption.style.copyWith(color: p.secondaryLabel, height: 1.45),
          ),
        ),
        group(context, [
          NavRow(
            key: const Key('licenses-row'),
            color: Palette.tileGrey,
            icon: Ic.fileText,
            title: l.openSourceLicenses,
            page: (_) => const LicensesPage(),
          ),
        ]),
        Center(
          child: Text('© 2026 ${Brand.nameEn}', style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
        ),
      ],
    );
  }
}

/// 설정 > 오픈소스·출처: first where data and parts come from (MET Norway,
/// Google ML Kit, Pretendard, PDQ: IP review 2026-11-27), then every
/// package's licence text (Dart from Flutter, Rust from cargo-about,
/// core/licenses.dart), grouped by package.
class LicensesPage extends StatefulWidget {
  const LicensesPage({super.key});
  @override
  State<LicensesPage> createState() => _LicensesPageState();
}

class _LicensesPageState extends State<LicensesPage> {
  Map<String, List<String>>? byPackage;

  /// Packages that have their own row under 출처.
  static const _credited = {'MET Norway (weather data)', 'Google ML Kit (Android)', 'Pretendard', 'PDQ (Meta)'};

  @override
  void initState() {
    super.initState();
    registerExtraLicenses();
    LicenseRegistry.licenses
        .fold<Map<String, List<String>>>({}, (m, e) {
          final text = e.paragraphs.map((p) => p.text).join('\n\n');
          for (final pkg in e.packages) {
            final list = m[pkg] ??= [];
            if (!list.contains(text)) list.add(text);
          }
          return m;
        })
        .then((m) {
          if (mounted) setState(() => byPackage = m);
        });
  }

  Widget _text(BuildContext c, String title, String? intro, String body) => SettingsScaffold(
    title: title,
    children: [
      if (intro != null)
        Padding(
          padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[3], Tokens.space[3], 0),
          child: Text(intro, style: Tokens.body.style.copyWith(color: paletteOf(c).label)),
        ),
      Padding(
        padding: EdgeInsets.all(Tokens.space[3]),
        child: Text(
          body,
          style: Tokens.caption.style.copyWith(color: paletteOf(c).secondaryLabel, fontFamily: 'monospace'),
        ),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final m = byPackage;
    final names = (m?.keys.where((k) => !_credited.contains(k)).toList() ?? [])..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));
    String body(String pkg, String fallback) => m?[pkg]?.join('\n\n────────\n\n') ?? fallback;
    return SettingsScaffold(
      title: l.openSourceLicenses,
      children: [
        group(context, header: l.creditsHeader, footer: l.creditsFooter, [
          NavRow(
            key: const Key('credit-weather'),
            color: Palette.tileBlue,
            icon: Ic.cloudSun,
            title: l.creditWeather,
            subtitle: l.creditWeatherSub,
            page: (c) => _text(c, l.creditWeather, l.creditWeatherInfo, metNorwayNotice),
          ),
          NavRow(
            key: const Key('credit-google'),
            color: Palette.tileOrange,
            icon: Ic.globe,
            title: l.creditGoogle,
            subtitle: l.creditGoogleSub,
            page: (c) => _text(c, l.creditGoogle, l.creditGoogleInfo, mlKitNotice),
          ),
          NavRow(
            key: const Key('credit-font'),
            color: Palette.tileIndigo,
            icon: Ic.textAa,
            title: l.creditFont,
            subtitle: l.creditFontSub,
            page: (c) => _text(c, l.creditFont, l.creditFontInfo, body('Pretendard', 'SIL Open Font License 1.1')),
          ),
          NavRow(
            key: const Key('credit-pdq'),
            color: Palette.tileTeal,
            icon: Ic.privacy,
            title: l.creditPdq,
            subtitle: l.creditPdqSub,
            page: (c) => _text(c, l.creditPdq, l.creditPdqInfo, pdqNotice),
          ),
        ]),
        if (m == null)
          const Padding(padding: EdgeInsets.all(40), child: CupertinoActivityIndicator())
        else
          group(context, header: l.partsHeader(names.length), [
            for (final n in names) NavRow(key: Key('license-$n'), title: n, page: (c) => _text(c, n, null, body(n, ''))),
          ]),
      ],
    );
  }
}

/// Settings > QR button: the themed QR page (qr_page.dart, tips 316/368).
class MyQrPage extends StatelessWidget {
  const MyQrPage({super.key, this.userId, this.title});

  /// Someone else's code (from their profile); mine when null.
  final String? userId;
  final String? title;

  @override
  Widget build(BuildContext context) => QrPage(userId: userId, title: title);
}
