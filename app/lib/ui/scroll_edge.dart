// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// iOS 27 scroll edge: a top bar is clear while the page is at the top; once
// something scrolls under it, that content fades into the page colour
// (pages with a wallpaper: frosted glass with a hairline).
// One listener at the app root tells each page's top bar whether its own
// page has scrolled (pages are told apart by their CupertinoPageScaffold).
import 'dart:ui' show ImageFilter;

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart' show kIsWeb;

import '../design/tokens.dart';
import 'glass.dart' show GlassTopBar;

class ScrollEdge {
  static final _flags = Expando<ValueNotifier<bool>>('scrollEdge');

  static Element? _page(BuildContext context) {
    Element? found;
    if (context is Element && context.widget is CupertinoPageScaffold) return context;
    context.visitAncestorElements((e) {
      if (e.widget is CupertinoPageScaffold) {
        found = e;
        return false;
      }
      return true;
    });
    return found;
  }

  /// Whether the page that holds [context] has content under its top bar.
  static ValueNotifier<bool>? of(BuildContext context) {
    final page = _page(context);
    if (page == null) return null;
    return _flags[page] ??= ValueNotifier(false);
  }

  /// The page colour of the page that holds [context] (null = none or
  /// see-through), so the scroll edge fade matches each page.
  static Color? pageColor(BuildContext context) {
    final w = _page(context)?.widget;
    final c = w is CupertinoPageScaffold ? w.backgroundColor : null;
    return c == null || c.a < 1 ? null : c;
  }

  static bool _onScroll(ScrollNotification n) {
    if (n.depth != 0 || n.metrics.axis != Axis.vertical) return false;
    final ctx = n.context;
    if (ctx == null) return false;
    final flag = of(ctx);
    if (flag == null) return false;
    // Lists that start at the bottom (chats) are "under the bar" whenever
    // they are not scrolled all the way back.
    final m = n.metrics;
    final under = m.axisDirection == AxisDirection.up ? m.extentAfter > 1 : m.pixels > m.minScrollExtent + 1;
    if (flag.value != under) flag.value = under;
    return false;
  }
}

/// Put once around the app: feeds [ScrollEdge].
class ScrollEdgeListener extends StatelessWidget {
  const ScrollEdgeListener({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => NotificationListener<ScrollNotification>(onNotification: ScrollEdge._onScroll, child: child);
}

/// iOS 27 "soft" scroll edge (Telegram iOS, Eric 2026-12-03): what scrolls
/// under the top bar fades into the page colour, blurring a little in the
/// phone apps (browsers draw blur hazy, so the web only fades). One fade
/// runs from the screen top ([total] pt tall, status bar [top] pt); a
/// piece of it from [from] to [to] can be drawn by whatever sits there
/// (the chat list draws it under its pinned folder tabs, not over them).
/// Shown only while the page has something under its bar.
class ScrollEdgeFade extends StatelessWidget {
  const ScrollEdgeFade({super.key, required this.color, required this.top, required this.total, this.from = 0, double? to, this.blur = true}) : to = to ?? total;
  final Color color;
  final double top, total, from, to;

  /// Off for 'solid' glass (power saving); never on the web.
  final bool blur;

  /// Status bar + bar height: where the blur gets lighter and stops.
  static double barBottom(double top) => top + GlassTopBar.height;

  @override
  Widget build(BuildContext context) {
    final flag = ScrollEdge.of(context);
    // Null when the band is empty: a SizedBox here would be a non-positioned
    // child, and the Stack would size itself to it (0 tall). With no status
    // bar (PC app, tests) the pinned bar then broke its sliver (2026-12-03).
    Widget? band(double a, double b, double sigma) {
      final s = a.clamp(from, to), e = b.clamp(from, to);
      if (e - s < 1) return null;
      return Positioned(
        top: s - from,
        height: e - s,
        left: 0,
        right: 0,
        child: ClipRect(child: BackdropFilter(filter: ImageFilter.blur(sigmaX: sigma, sigmaY: sigma), child: const SizedBox.expand())),
      );
    }

    final piece = Stack(
      clipBehavior: Clip.none,
      children: [
        if (blur && !kIsWeb) ...[?band(0, top, Tokens.edgeBlur), ?band(top, barBottom(top), Tokens.edgeBlur / 2)],
        Positioned(
          top: 0,
          height: to - from,
          left: 0,
          right: 0,
          child: CustomPaint(painter: _FadePainter(color, top, total, from)),
        ),
      ],
    );
    return IgnorePointer(
      child: flag == null
          ? piece
          : ValueListenableBuilder<bool>(
              valueListenable: flag,
              builder: (_, on, child) => AnimatedOpacity(opacity: on ? 1 : 0, duration: const Duration(milliseconds: 180), child: child),
              child: piece,
            ),
    );
  }
}

class _FadePainter extends CustomPainter {
  _FadePainter(this.color, this.top, this.total, this.from);
  final Color color;
  final double top, total, from;

  @override
  void paint(Canvas canvas, Size size) {
    final whole = Rect.fromLTWH(0, -from, size.width, total);
    final gradient = LinearGradient(
      begin: Alignment.topCenter,
      end: Alignment.bottomCenter,
      colors: [for (final a in Tokens.edgeFade) color.withValues(alpha: a)],
      stops: [0, top / total, for (final f in Tokens.edgeFadeAt) (top + (total - top) * f) / total, 1],
    );
    canvas.drawRect(Offset.zero & size, Paint()..shader = gradient.createShader(whole));
  }

  @override
  bool shouldRepaint(_FadePainter old) => old.color != color || old.top != top || old.total != total || old.from != from;
}
