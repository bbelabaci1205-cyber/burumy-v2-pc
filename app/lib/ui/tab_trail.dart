// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 탭 바꾸기 점 꼬리 (D 점 언어; Eric approved 2026-12-04, first drawn for
// v1's brand layer 2026-11-21): when the bottom tab changes, the selected
// pill slides to the new tab and leaves a short trail of accent-coloured
// dots behind it. The dots only live while the pill travels; at rest the
// bar looks exactly as before. Switched off (Settings > Appearance,
// 움직임 효과, power saving or reduce motion) the bar keeps its old
// per-tab pill, so turning it off restores the earlier look exactly.
import 'dart:math' as math;

import 'package:flutter/cupertino.dart';

import '../design/tokens.dart';

/// Whether the trail runs; set by the app on every rebuild (like
/// [Glass.level]) from the pref 'tab_trail' (on by default) and 움직임 효과.
class TabTrail {
  static bool on = true;
  static const pref = 'tab_trail';
}

/// The selected-tab pill as its own layer under the tab buttons: it slides
/// between tabs and draws the dot trail while it moves.
class SlidingTabPill extends StatefulWidget {
  const SlidingTabPill({super.key, required this.index, required this.count, required this.color, required this.dots, required this.radius});
  final int index, count;
  final Color color, dots;
  final double radius;

  @override
  State<SlidingTabPill> createState() => _SlidingTabPillState();
}

class _SlidingTabPillState extends State<SlidingTabPill> with SingleTickerProviderStateMixin {
  late final AnimationController c = AnimationController(vsync: this, duration: Tokens.tabTrailMove, value: 1);
  late double from = widget.index.toDouble();
  late double to = widget.index.toDouble();

  @override
  void didUpdateWidget(SlidingTabPill old) {
    super.didUpdateWidget(old);
    if (widget.index == old.index) return;
    // A tap mid-move starts from where the pill is now.
    from = place;
    to = widget.index.toDouble();
    if (MediaQuery.disableAnimationsOf(context)) {
      c.value = 1;
    } else {
      c.forward(from: 0);
    }
  }

  /// Where the pill is, in tabs (0 = first tab).
  double get place => from + (to - from) * Curves.easeOutCubic.transform(c.value);

  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => IgnorePointer(
    child: LayoutBuilder(
      builder: (context, box) {
        final w = box.maxWidth / widget.count;
        return AnimatedBuilder(
          animation: c,
          builder: (context, _) {
            final x = place * w;
            final t = c.value;
            return Stack(
              clipBehavior: Clip.none,
              children: [
                if (t < 1 && from != to)
                  Positioned.fill(
                    child: CustomPaint(
                      key: const Key('tab-trail-dots'),
                      painter: TrailDots(left: x, width: w, fromLeft: from * w, toRight: to > from, t: t, color: widget.dots),
                    ),
                  ),
                Positioned(
                  key: const Key('tab-pill'),
                  left: x,
                  top: 0,
                  bottom: 0,
                  width: w,
                  child: DecoratedBox(
                    decoration: BoxDecoration(color: widget.color, borderRadius: BorderRadius.circular(widget.radius)),
                  ),
                ),
              ],
            );
          },
        );
      },
    ),
  );
}

/// The dots behind the moving pill: spread over the road it has already
/// travelled (at most [Tokens.tabTrailLength]), biggest and strongest just
/// behind it, smaller and fainter further back. They swell in as the pill
/// leaves and are all gone by the time it stops.
class TrailDots extends CustomPainter {
  TrailDots({required this.left, required this.width, required this.fromLeft, required this.toRight, required this.t, required this.color});
  final double left, width, fromLeft, t;
  final bool toRight;
  final Color color;

  static final grains = List.generate(Tokens.tabTrailGrains, (i) {
    final r = math.Random(i * 13 + 5);
    return (u: (i + r.nextDouble()) / Tokens.tabTrailGrains, y: 0.2 + r.nextDouble() * 0.6, s: r.nextDouble());
  });

  @override
  void paint(Canvas canvas, Size size) {
    final strength = math.sin(math.pi * math.min(1.0, t * 1.08));
    if (strength <= 0) return;
    // The back edge of the pill and how far it has come from its start.
    final back = toRight ? left + width * 0.08 : left + width * 0.92;
    final road = math.min(Tokens.tabTrailLength, (left - fromLeft).abs() + width * 0.1);
    if (road <= 0) return;
    final p = Paint()..isAntiAlias = true;
    for (final g in grains) {
      final along = g.u * road;
      // Grains drift a touch further back as the pill settles.
      final x = back + (toRight ? -1 : 1) * (along + (1 - t) * 6 * g.u);
      final r = Tokens.tabTrailDotMin + (Tokens.tabTrailDotMax - Tokens.tabTrailDotMin) * (1 - g.u) * (0.6 + 0.4 * g.s);
      p.color = color.withValues(alpha: color.a * strength * (1 - g.u * 0.75) * 0.9);
      canvas.drawCircle(Offset(x, g.y * size.height), r, p);
    }
  }

  @override
  bool shouldRepaint(TrailDots old) => old.t != t || old.left != left || old.color != color || old.toRight != toRight;
}
