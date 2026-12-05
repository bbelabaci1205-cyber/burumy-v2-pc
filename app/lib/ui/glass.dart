// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Glass pieces of the main screens (Eric's v1 look, 2026-11-24): round glass
// buttons, a top bar with a small centred title, and the floating tab bar.
import 'dart:ui' show ImageFilter;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/cupertino.dart';

import '../design/tokens.dart';
import 'common.dart';
import 'panel.dart' show PanelScope;
import 'scroll_edge.dart';
import 'tab_trail.dart';
import '../design/icons.dart';

/// Frosted fill used by the round buttons and the tab bar.
/// iOS 27: lighter glass in both modes (dark glass is lighter than in 26).
Color glassFill(Palette p) => switch (Glass.level) {
  'clear' => p.dark ? const Color(0x5C3A3A3C) : const Color(0x73FFFFFF),
  'solid' => p.dark ? const Color(0xFF2C2C2E) : const Color(0xFFFFFFFF),
  _ => p.dark ? const Color(0x993A3A3C) : const Color(0xB8FFFFFF),
};

/// Settings > Appearance > Glass: 'clear', 'normal' or 'solid' (power
/// saving also makes it solid). Set by the app on every rebuild.
class Glass {
  static String level = 'normal';
}

/// iOS 27 Liquid Glass surface (measured from iPhone screenshots,
/// 2026-11-24): the page shows through (blur + light tint), a clearly drawn
/// thin edge instead of a heavy shadow, a bright highlight along the top and
/// only a faint shadow underneath. Used by every glass control.
class LiquidGlass extends StatelessWidget {
  const LiquidGlass({super.key, required this.radius, required this.child, this.shadow = true, this.rim = true, this.flat = false});
  final double radius;
  final Widget child;
  final bool shadow;

  /// The hairline edge; off for fields that iOS draws without one (search).
  final bool rim;

  /// No blur and no shadow: the browser draws both soft and hazy, so the
  /// web keeps only the fill and the thin edge (Eric 2026-11-26).
  final bool flat;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    final r = BorderRadius.circular(radius);
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: r,
        boxShadow: shadow && !flat ? [BoxShadow(color: Color(p.dark ? 0x2E000000 : 0x0D000000), blurRadius: 10, offset: const Offset(0, 2))] : null,
      ),
      child: ClipRRect(
        borderRadius: r,
        child: BackdropFilter(
          // Browsers draw a grey ring where the blur meets the clip, so an
          // edgeless field skips the blur on the web (Eric 2026-11-26).
          enabled: !flat && (rim || !kIsWeb),
          filter: ImageFilter.blur(sigmaX: 16, sigmaY: 16),
          child: CustomPaint(
            foregroundPainter: rim ? _Rim(radius, p.dark) : null,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: flat ? (p.dark ? const Color(0xFF2C2C2E) : const Color(0xFFFFFFFF)) : glassFill(p),
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [Color(p.dark ? 0x14FFFFFF : 0x40FFFFFF), const Color(0x00FFFFFF)],
                  stops: const [0, 0.55],
                ),
              ),
              child: child,
            ),
          ),
        ),
      ),
    );
  }
}

/// The iOS 27 glass edge (hairline + top highlight) around any rounded box.
extension GlassEdge on Widget {
  Widget glassEdge({required double radius}) => Builder(
    builder: (c) => CustomPaint(foregroundPainter: _Rim(radius, paletteOf(c).dark), child: this),
  );
}

class _Rim extends CustomPainter {
  _Rim(this.radius, this.dark);
  final double radius;
  final bool dark;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    // The defined edge (iOS 27): a hairline that separates glass from the page.
    final edge = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 0.6
      ..color = dark ? const Color(0x33FFFFFF) : const Color(0x3D000000);
    canvas.drawRRect(RRect.fromRectAndRadius(rect.deflate(0.3), Radius.circular(radius)), edge);
    // Bright highlight just inside, strongest at the top.
    final shine = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1
      ..shader = LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: dark ? const [Color(0x66FFFFFF), Color(0x0AFFFFFF), Color(0x1FFFFFFF)] : const [Color(0xFFFFFFFF), Color(0x40FFFFFF), Color(0x99FFFFFF)],
      ).createShader(rect);
    canvas.drawRRect(RRect.fromRectAndRadius(rect.deflate(1.1), Radius.circular((radius - 1).clamp(0, radius))), shine);
  }

  @override
  bool shouldRepaint(_Rim old) => old.dark != dark || old.radius != radius;
}

/// Round glass button (44 pt) for the top bars.
/// iOS 27 confirm button: filled accent circle with a white tick.
class AccentCircle extends StatelessWidget {
  const AccentCircle({super.key, required this.icon, required this.onTap});
  final IconData icon;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return GestureDetector(
      onTap: onTap,
      behavior: HitTestBehavior.opaque,
      child: Container(
        width: Tokens.closeButton,
        height: Tokens.closeButton,
        decoration: BoxDecoration(color: p.accent, shape: BoxShape.circle),
        child: Icon(icon, size: Tokens.closeIcon, color: p.onAccent),
      ),
    );
  }
}

class GlassCircle extends StatelessWidget {
  const GlassCircle({super.key, required this.child, this.onTap, this.onLongPress, this.size = 44});
  final Widget child;
  final VoidCallback? onTap, onLongPress;
  final double size;

  /// The usual icon look inside a [GlassCircle].
  static Widget icon(BuildContext context, IconData i, {double size = 22}) => Icon(i, size: size, color: paletteOf(context).label);

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      onTap: onTap,
      onLongPress: onLongPress,
      behavior: HitTestBehavior.opaque,
      child: LiquidGlass(
        radius: size / 2,
        // Web: the top-bar buttons are plain (no blur haze), Eric 2026-11-26.
        flat: kIsWeb,
        child: SizedBox(
          width: size,
          height: size,
          child: Center(child: child),
        ),
      ),
    );
  }
}

/// Round glass back button for the left of a navigation bar (Telegram /
/// iOS 26 look); a cross on full-screen sheets.
class GlassBack extends StatelessWidget {
  const GlassBack({super.key, this.close = false, this.onLongPress});
  final bool close;

  /// Hold (Safari-style): the places I came through (chat pages).
  final VoidCallback? onLongPress;

  @override
  Widget build(BuildContext context) => GlassCircle(
    key: const Key('back'),
    onTap: () async {
      final nav = Navigator.of(context);
      // A tool page inside the attach card is the first page of its own
      // little navigator, so maybePop would do nothing (Eric 2026-12-02:
      // 위치 · 일정 ✕ didn't close). A ✕ always closes: pop that page too.
      if (await nav.maybePop()) return;
      // The first page of a centred card (PC settings): back closes the card.
      if (context.mounted) {
        final panel = PanelScope.of(context);
        if (panel != null) return panel.close();
      }
      if (close && context.mounted && nav != Navigator.of(context, rootNavigator: true)) nav.pop();
    },
    onLongPress: onLongPress,
    child: close ? GlassCircle.icon(context, Ic.close) : GlassCircle.icon(context, Ic.back, size: Tokens.backChevron),
  );
}

/// Confirm button of an iOS 26+ sheet: a filled accent circle with a white
/// check mark (dimmed while there is nothing to save).
class GlassDone extends StatelessWidget {
  const GlassDone({super.key, this.onTap, this.size = 44});
  final VoidCallback? onTap;
  final double size;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return GestureDetector(
      onTap: onTap,
      behavior: HitTestBehavior.opaque,
      child: Container(
        width: size,
        height: size,
        decoration: BoxDecoration(color: onTap == null ? p.accent.withValues(alpha: 0.35) : p.accent, shape: BoxShape.circle),
        child: const Icon(Ic.check, color: Color(0xFFFFFFFF), size: 22),
      ),
    );
  }
}

/// Glass capsule with a short word (for example "편집"), 44 pt tall.
class GlassPill extends StatelessWidget {
  const GlassPill({super.key, required this.text, this.onTap});
  final String text;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return GestureDetector(
      onTap: onTap,
      behavior: HitTestBehavior.opaque,
      child: LiquidGlass(
        radius: 22,
        child: Container(
          height: 44,
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[3]),
          // Hug the word even where the parent offers the whole bar width.
          child: Center(
            widthFactor: 1,
            child: Text(text, maxLines: 1, style: Tokens.body.style.copyWith(color: p.label)),
          ),
        ),
      ),
    );
  }
}

/// Top bar (iOS 27): round glass buttons on both sides and a semibold
/// title in the middle. Clear while the page is at the top; once content
/// scrolls under it, the content fades into the page colour (iOS 27 "soft"
/// scroll edge, Telegram iOS; Eric 2026-12-03). [fade] false (chats with a
/// wallpaper) keeps the older frosted sheet with a hairline.
class GlassTopBar extends StatefulWidget implements ObstructingPreferredSizeWidget {
  const GlassTopBar({
    super.key,
    this.title,
    this.middle,
    this.leading = const [],
    this.trailing = const [],
    this.back = false,
    this.tint,
    this.titleOnScroll = false,
    this.full,
    this.middleInset = 96,
    this.lift = iosLift,
    this.fade = true,
    this.ownEdge = false,
  });

  /// Fills the whole bar instead of the left / middle / right layout (for
  /// example the in-chat search field with its round X).
  final Widget? full;

  /// Same arguments as CupertinoNavigationBar, so every page uses this bar.
  factory GlassTopBar.nav({
    Key? key,
    Widget? leading,
    Widget? middle,
    Widget? trailing,
    Color? backgroundColor,
    Border? border,
    double middleInset = 96,
    double lift = iosLift,
    bool fade = true,
  }) => GlassTopBar(
    key: key,
    fade: fade,
    middleInset: middleInset,
    lift: lift,
    middle: middle == null
        ? null
        : Builder(
            builder: (c) => DefaultTextStyle(
              style: Tokens.body.style.copyWith(color: paletteOf(c).label, fontWeight: Tokens.semi),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              child: middle,
            ),
          ),
    leading: [?leading],
    trailing: [?trailing],
    tint: backgroundColor,
  );

  /// Room kept on each side of the middle for the round buttons.
  final double middleInset;

  /// Moves the buttons and title up by this much. iOS 27: back button
  /// centre 22pt under the status bar (8pt higher than a plain 60pt bar).
  final double lift;
  static const iosLift = (height - Tokens.closeButton) / 2;

  /// Page colour behind the bar.
  final Color? tint;

  /// Soft scroll edge (fade into the page colour) instead of the sheet.
  final bool fade;

  /// The page draws the scroll edge itself, under its own pinned controls
  /// (the chat list's folder tabs), so the bar draws none.
  final bool ownEdge;
  final String? title;

  /// Anything other than a plain title (for example a segmented control).
  final Widget? middle;
  final List<Widget> leading;
  final List<Widget> trailing;

  /// Show the round back button first on the left.
  final bool back;

  /// The page shows its own big title: the bar's small one appears only
  /// once the page scrolls (iOS large-title pages).
  final bool titleOnScroll;

  static const height = 60.0;

  @override
  Size get preferredSize => const Size.fromHeight(height);

  @override
  bool shouldFullyObstruct(BuildContext context) => false;

  @override
  State<GlassTopBar> createState() => _GlassTopBarState();
}

class _GlassTopBarState extends State<GlassTopBar> {
  ValueNotifier<bool>? under;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    under = ScrollEdge.of(context);
  }

  Widget title(Palette p) => Text(
    widget.title ?? '',
    key: const Key('bar-title'),
    maxLines: 1,
    overflow: TextOverflow.ellipsis,
    style: Tokens.body.style.copyWith(color: p.label, fontWeight: Tokens.semi),
  );

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    final w = widget;
    final top = MediaQuery.paddingOf(context).top;
    final left = [
      if (w.back)
        GlassCircle(
          key: const Key('back'),
          onTap: () => Navigator.of(context).maybePop(),
          child: GlassCircle.icon(context, Ic.back, size: Tokens.backChevron),
        ),
      ...w.leading,
    ];
    Widget side(List<Widget> items) => Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (var i = 0; i < items.length; i++) ...[if (i > 0) SizedBox(width: Tokens.space[1]), items[i]],
      ],
    );
    final bar = Padding(
      padding: EdgeInsets.fromLTRB(Tokens.space[3], top, Tokens.space[3], 2 * w.lift),
      child: SizedBox(
        height: GlassTopBar.height - 2 * w.lift,
        child: w.full != null
            ? Center(child: w.full)
            : Stack(
                alignment: Alignment.center,
                children: [
                  Padding(
                    padding: EdgeInsets.symmetric(horizontal: w.middleInset),
                    child: Center(
                      child:
                          w.middle ??
                          (w.titleOnScroll && under != null
                              ? ValueListenableBuilder<bool>(
                                  valueListenable: under!,
                                  builder: (_, on, t) => AnimatedOpacity(opacity: on ? 1 : 0, duration: const Duration(milliseconds: 180), child: t),
                                  child: title(p),
                                )
                              : title(p)),
                    ),
                  ),
                  Align(alignment: Alignment.centerLeft, child: side(left)),
                  Align(alignment: Alignment.centerRight, child: side(w.trailing)),
                ],
              ),
      ),
    );
    final flag = under;
    // Web (Eric 2026-11-26): browsers draw the blur hazy, so the web never
    // blurs; the phone and PC apps keep the glass.
    final solid = kIsWeb || Glass.level == 'solid';
    // iOS 27 scroll edge effect (Eric 2026-12-03, Telegram iOS): pages with
    // a plain colour get no sheet and no hairline; what scrolls under the
    // bar fades into the page colour. Chats (wallpaper) and see-through
    // pages keep the frosted sheet: a flat fade would hide the picture.
    final page = ScrollEdge.pageColor(context);
    final fadeTo = w.fade ? page : null;
    final total = top + GlassTopBar.height + Tokens.edgeFadeBelow;
    Widget frost(bool on) => IgnorePointer(
      child: AnimatedOpacity(
        opacity: on ? 1 : 0,
        duration: const Duration(milliseconds: 180),
        child: ClipRect(
          child: BackdropFilter(
            enabled: !solid,
            filter: ImageFilter.blur(sigmaX: 20, sigmaY: 20),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: kIsWeb
                    ? p.list
                    : solid
                    ? (p.dark ? const Color(0xFF1C1C1E) : const Color(0xFFFCFCFE))
                    : Glass.level == 'clear'
                    ? (p.dark ? const Color(0xA61C1C1E) : const Color(0xB3FCFCFE))
                    : (p.dark ? const Color(0xD91C1C1E) : const Color(0xE6FCFCFE)),
                border: Border(bottom: BorderSide(color: p.dark ? const Color(0x33FFFFFF) : const Color(0x24000000), width: 0.5)),
              ),
              child: const SizedBox.expand(),
            ),
          ),
        ),
      ),
    );
    return SizedBox(
      height: top + GlassTopBar.height,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          if (flag != null && !w.ownEdge)
            fadeTo != null
                ? Positioned(
                    top: 0,
                    left: 0,
                    right: 0,
                    height: total,
                    child: ScrollEdgeFade(color: fadeTo, top: top, total: total, blur: !solid),
                  )
                : Positioned.fill(
                    child: ValueListenableBuilder<bool>(valueListenable: flag, builder: (_, on, _) => frost(on)),
                  ),
          Positioned.fill(child: bar),
        ],
      ),
    );
  }
}

/// iOS 27 scroll edge at the bottom: the content under the floating tab
/// bar fades into the page colour (Telegram iOS; Eric 2026-12-03).
class TabBarFade extends StatelessWidget {
  const TabBarFade({super.key, required this.color});
  final Color color;

  @override
  Widget build(BuildContext context) => IgnorePointer(
    child: SizedBox(
      height: FloatingTabBar.room(context) + Tokens.edgeFadeTab,
      child: DecoratedBox(
        decoration: BoxDecoration(
          gradient: LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [for (final a in Tokens.edgeFadeTabAlpha) color.withValues(alpha: a)],
          ),
        ),
      ),
    ),
  );
}

class GlassTab {
  const GlassTab(this.icon, this.activeIcon, this.label, {this.key, this.badge = 0});
  final IconData icon;
  final IconData activeIcon;
  final String label;
  final Key? key;

  /// iOS tab badge: a red count on the icon (0 = none).
  final int badge;
}

/// iOS badge (UITabBarItem): system red capsule, 18 pt tall, white
/// 13 pt digits; over 999 shows "999+".
class TabBadge extends StatelessWidget {
  const TabBadge({super.key, required this.count});
  final int count;

  static const height = 18.0;

  @override
  Widget build(BuildContext context) => Container(
    height: height,
    constraints: const BoxConstraints(minWidth: height),
    padding: EdgeInsets.symmetric(horizontal: Tokens.space[0] + 1),
    alignment: Alignment.center,
    decoration: BoxDecoration(color: Palette.tileRed, borderRadius: BorderRadius.circular(height / 2)),
    child: Text(
      count > 999 ? '999+' : '$count',
      style: Tokens.caption.style.copyWith(color: const Color(0xFFFFFFFF), fontSize: 13, height: 1, fontWeight: FontWeight.w500),
    ),
  );
}

/// Floating capsule tab bar; the chosen tab sits on a lifted pill.
class FloatingTabBar extends StatelessWidget {
  const FloatingTabBar({super.key, required this.tabs, required this.index, required this.onTap, this.onHold});
  final List<GlassTab> tabs;
  final int index;
  final ValueChanged<int> onTap;

  /// Holding a tab (Settings: switch accounts, like Telegram).
  final ValueChanged<int>? onHold;

  /// iOS 27 tab bar: 63 pt capsule, selected tab on a soft grey pill.
  static const height = 63.0;

  /// iOS 27 / Telegram: the capsule sits 21 pt from the side edges and,
  /// on phones with a home bar, 21 pt from the bottom edge (over the home
  /// indicator's safe area, not above it). No home bar: a small gap.
  static const edge = 21.0;
  static double bottomGap(BuildContext context) {
    final safe = MediaQuery.paddingOf(context).bottom;
    return safe > 0 ? edge : Tokens.space[2];
  }

  /// Room the pages keep free at the bottom for the bar.
  static double room(BuildContext context) => height + bottomGap(context);

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    final pill = p.dark ? const Color(0x33FFFFFF) : const Color(0x14000000);
    final trail = TabTrail.on && !MediaQuery.disableAnimationsOf(context);
    return Padding(
      padding: EdgeInsets.fromLTRB(edge, 0, edge, bottomGap(context)),
      child: SizedBox(
        height: height,
        child: LiquidGlass(
          radius: height / 2,
          child: Container(
            padding: const EdgeInsets.all(4),
            child: Stack(
              children: [
                // 점 꼬리 on: one pill slides between tabs (tab_trail.dart).
                trail ? Positioned.fill(child: SlidingTabPill(index: index, count: tabs.length, color: pill, dots: p.accent, radius: (height - 8) / 2)) : const SizedBox.shrink(),
                Row(
                  children: [
                for (var i = 0; i < tabs.length; i++)
                  Expanded(
                    child: GestureDetector(
                      key: tabs[i].key,
                      behavior: HitTestBehavior.opaque,
                      onTap: () => onTap(i),
                      onLongPress: onHold == null ? null : () => onHold!(i),
                      child: AnimatedContainer(
                        duration: const Duration(milliseconds: 220),
                        curve: Curves.easeOut,
                        decoration: BoxDecoration(color: i == index && !trail ? pill : const Color(0x00FFFFFF), borderRadius: BorderRadius.circular((height - 8) / 2)),
                        child: Column(
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            Stack(
                              clipBehavior: Clip.none,
                              children: [
                                // iOS 27: every tab icon filled; the chosen one in the accent (Eric 2026-12-05).
                                Icon(Ic.solid(tabs[i].activeIcon), size: Tokens.tabIcon, color: i == index ? p.accent : p.label),
                                if (tabs[i].badge > 0)
                                  Positioned(
                                    left: Tokens.tabIcon * 0.6,
                                    top: -Tokens.space[0],
                                    child: TabBadge(key: Key('tab-badge-$i'), count: tabs[i].badge),
                                  ),
                              ],
                            ),
                            const SizedBox(height: 2),
                            Text(tabs[i].label, style: Tokens.tabLabel.style.copyWith(fontSize: 11, color: i == index ? p.accent : p.label)),
                          ],
                        ),
                      ),
                    ),
                  ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
