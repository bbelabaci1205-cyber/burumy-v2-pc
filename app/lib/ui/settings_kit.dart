// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Building blocks of the Settings screens (iOS Settings look, Telegram
// layout): page frame, header card, switch rows and choice rows that read
// and write the on-device settings kept in AppState.
import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../design/tokens.dart';
import 'common.dart';
import 'ios.dart';
import 'glass.dart';
import 'ios_route.dart';
import 'wide.dart';
import '../design/icons.dart';

/// A settings sub-page: grey grouped background, glass top bar with a back
/// button and a small title, rows scrolling underneath.
///
/// Settings search (Eric 2026-12-05): when the page was opened from a
/// search result ([SettingsJump]) it scrolls to that row and flashes it.
class SettingsScaffold extends StatefulWidget {
  const SettingsScaffold({super.key, required this.title, required this.children, this.trailing = const []});
  final String title;
  final List<Widget> children;
  final List<Widget> trailing;

  @override
  State<SettingsScaffold> createState() => _SettingsScaffoldState();
}

class _SettingsScaffoldState extends State<SettingsScaffold> {
  /// The row a search result asked for (its widget key), once.
  String? target;

  @override
  void initState() {
    super.initState();
    target = SettingsJump.take();
    if (target != null) WidgetsBinding.instance.addPostFrameCallback((_) => SettingsJump.run(context, target!));
  }

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    final children = widget.children;
    // PC app: kept to a readable width in the right pane, wherever it was opened from.
    return WidePage(
      child: CupertinoPageScaffold(
        backgroundColor: p.background,
        // iOS 27: with a header card the small title only shows once the
        // card scrolls under the bar.
        navigationBar: GlassTopBar(title: widget.title, back: true, trailing: widget.trailing, tint: p.background, titleOnScroll: children.isNotEmpty && children.first is HeaderCard),
        child: ListView(
          // Jumping to a row: build the whole (short) page so it can be found.
          scrollCacheExtent: target == null ? null : const ScrollCacheExtent.pixels(6000),
          padding: EdgeInsets.only(top: MediaQuery.paddingOf(context).top + GlassTopBar.height, bottom: MediaQuery.paddingOf(context).bottom + Tokens.space[5]),
          children: children,
        ),
      ),
    );
  }
}

/// Settings search → the page that holds the setting: scroll the row into
/// view and flash it once, so the eye lands on it (iPhone Settings search).
class SettingsJump {
  static String? _target;
  static DateTime? _at;

  /// Ask the next settings page to show the row with this key.
  static void to(String? key) {
    _target = key;
    _at = DateTime.now();
  }

  /// The key for the page being built now (only right after [to]).
  static String? take() {
    final t = _target, at = _at;
    _target = null;
    if (t == null || at == null || DateTime.now().difference(at) > const Duration(seconds: 3)) return null;
    return t;
  }

  static Element? _find(Element root, bool Function(Element) hit) {
    Element? found;
    void visit(Element e) {
      if (found != null) return;
      if (hit(e)) {
        found = e;
        return;
      }
      e.visitChildElements(visit);
    }

    root.visitChildElements(visit);
    return found;
  }

  /// Waits for the page to finish sliding in, then scrolls and flashes.
  static Future<void> run(BuildContext context, String key) async {
    final anim = ModalRoute.of(context)?.animation;
    if (anim != null && anim.status != AnimationStatus.completed) {
      await Future.any([
        Future.delayed(const Duration(milliseconds: 700)),
        Future(() async {
          while (anim.status != AnimationStatus.completed) {
            await Future.delayed(const Duration(milliseconds: 30));
          }
        }),
      ]);
    }
    if (!context.mounted) return;
    final hit = _find(context as Element, (e) => e.widget.key == ValueKey<String>(key));
    if (hit == null) return;
    // The whole row: the tile under the keyed widget, or the tile around it
    // (a switch's key sits inside its row).
    Element? row = hit.widget is CupertinoListTile ? hit : _find(hit, (e) => e.widget is CupertinoListTile);
    if (row == null) {
      hit.visitAncestorElements((a) {
        if (a.widget is CupertinoListTile) {
          row = a;
          return false;
        }
        return a.widget is! SettingsScaffold;
      });
    }
    final target = row ?? hit;
    final overlay = Overlay.maybeOf(context);
    final color = paletteOf(context).accent;
    await Scrollable.ensureVisible(target, alignment: 0.4, duration: const Duration(milliseconds: 320), curve: Curves.easeOutCubic);
    if (!target.mounted) return;
    // Clip the flash to the row's card (its round corners).
    Element? card;
    target.visitAncestorElements((a) {
      if (a.widget is ClipPath) {
        card = a;
        return false;
      }
      return a.widget is! SettingsScaffold;
    });
    if (overlay == null || !overlay.mounted) return;
    final box = target.renderObject, ob = overlay.context.findRenderObject();
    if (box is! RenderBox || ob is! RenderBox || !box.hasSize) return;
    Rect rectOf(RenderBox b) => b.localToGlobal(Offset.zero, ancestor: ob) & b.size;
    final rowRect = rectOf(box);
    final cb = card?.renderObject;
    final cardRect = cb is RenderBox && cb.hasSize ? rectOf(cb) : rowRect;
    late OverlayEntry entry;
    entry = OverlayEntry(
      builder: (_) => _Flash(key: const Key('settings-jump-flash'), card: cardRect, row: rowRect, color: color, rounded: card != null, done: () => entry.remove()),
    );
    overlay.insert(entry);
  }
}

/// A soft accent glow over one row: in, hold, out (about 1.6 s).
class _Flash extends StatefulWidget {
  const _Flash({super.key, required this.card, required this.row, required this.color, required this.rounded, required this.done});
  final Rect card, row;
  final Color color;
  final bool rounded;
  final VoidCallback done;

  @override
  State<_Flash> createState() => _FlashState();
}

class _FlashState extends State<_Flash> with SingleTickerProviderStateMixin {
  late final AnimationController c = AnimationController(vsync: this, duration: const Duration(milliseconds: 1600))
    ..forward().whenComplete(() {
      if (mounted) widget.done();
    });

  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final shape = RoundedSuperellipseBorder(borderRadius: BorderRadius.circular(widget.rounded ? 26 : 0));
    final r = widget.row.shift(-widget.card.topLeft);
    return Positioned.fromRect(
      rect: widget.card,
      child: IgnorePointer(
        child: ClipPath(
          clipper: ShapeBorderClipper(shape: shape),
          child: AnimatedBuilder(
            animation: c,
            builder: (_, _) {
              // 0–10 % in, hold to 50 %, then fade out.
              final v = c.value;
              final a = v < .1 ? v / .1 : (v < .5 ? 1.0 : 1 - (v - .5) / .5);
              return Stack(
                children: [
                  Positioned.fromRect(
                    rect: r,
                    child: ColoredBox(color: widget.color.withValues(alpha: .18 * Curves.easeOut.transform(a.clamp(0, 1)))),
                  ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}

/// A slider row (iOS 27 Settings): title and its value on top, the slider,
/// then one plain line saying what it changes.
class SliderRow extends StatelessWidget {
  const SliderRow({super.key, required this.title, required this.value, required this.info, required this.slider, this.start, this.end});
  final String title;
  final String value;
  final String info;
  final Widget slider;
  final Widget? start, end;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return Padding(
      padding: EdgeInsets.fromLTRB(20, Tokens.space[2], 17, Tokens.space[2]),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(title, style: Tokens.body.style.copyWith(color: p.label)),
              ),
              Text(value, style: Tokens.body.style.copyWith(color: p.accent)),
            ],
          ),
          Row(
            children: [
              ?start,
              Expanded(child: slider),
              ?end,
            ],
          ),
          Text(info, style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
        ],
      ),
    );
  }
}

/// One card of rows (iOS inset grouped list).
Widget group(BuildContext context, List<Widget> rows, {String? header, String? footer, bool error = false}) => IosSection(
  header: header == null ? null : sectionHeader(context, header),
  footer: footer == null ? null : sectionFooter(context, footer, error: error),
  children: rows,
);

/// The card at the top of a settings page: big icon, title, one line.
class HeaderCard extends StatelessWidget {
  const HeaderCard({super.key, required this.color, required this.icon, required this.title, required this.body});
  final Color color;
  final IconData icon;
  final String title;
  final String body;

  /// v1 look (Eric 2026-11-25): big tile, title and words on the left.
  static const tile = 60.0;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return Container(
      width: double.infinity,
      margin: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[4] + Tokens.space[0], Tokens.space[3], 0),
      padding: EdgeInsets.fromLTRB(Tokens.space[3] + Tokens.space[0], Tokens.space[3], Tokens.space[3] + Tokens.space[0], Tokens.space[3]),
      decoration: BoxDecoration(color: p.card, borderRadius: BorderRadius.circular(Tokens.radius[3])),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Container(
            width: tile,
            height: tile,
            decoration: BoxDecoration(color: color, borderRadius: BorderRadius.circular(Tokens.radius[2])),
            child: Icon(Ic.solid(icon), size: 34, color: const Color(0xFFFFFFFF)),
          ),
          // iOS 27 Settings (일반, 손쉬운 사용): 22 semibold title, 17 words.
          SizedBox(height: Tokens.space[2] + Tokens.space[0]),
          Text(title, style: Tokens.headerTitle.style.copyWith(color: p.label)),
          SizedBox(height: Tokens.space[0]),
          Text(body, style: Tokens.body.style.copyWith(color: p.secondaryLabel)),
        ],
      ),
    );
  }
}

/// A row that opens another page.
class NavRow extends StatelessWidget {
  const NavRow({super.key, this.color, this.icon, required this.title, this.subtitle, this.value, this.page, this.onTap, this.danger = false});
  final Color? color;
  final IconData? icon;
  final String title;

  /// Small grey line under the title (Telegram: "11개 예외").
  final String? subtitle;
  final String? value;
  final WidgetBuilder? page;
  final VoidCallback? onTap;
  final bool danger;

  @override
  Widget build(BuildContext context) {
    return IosTile(
      leading: icon == null ? null : iconTile(color ?? Palette.tileGrey, icon!),
      title: Text(title, style: danger ? const TextStyle(color: Palette.tileRed) : null),
      subtitle: subtitle == null ? null : Text(subtitle!),
      // Big text (큰 글씨 모드): a long value gives way to the title.
      additionalInfo: value == null
          ? null
          : ConstrainedBox(
              constraints: BoxConstraints(maxWidth: MediaQuery.sizeOf(context).width * 0.4),
              child: Text(value!, maxLines: 1, overflow: TextOverflow.ellipsis),
            ),
      trailing: page == null && onTap == null || danger ? null : const IosChevron(),
      onTap: onTap ?? (page == null ? null : () => Navigator.of(context).push(IosPageRoute(builder: page!))),
    );
  }
}

/// A switch kept in the on-device settings ("1" / "0").
class PrefSwitch extends StatelessWidget {
  const PrefSwitch(this.prefKey, {super.key, required this.title, this.subtitle, this.color, this.icon, this.fallback = false, this.onChanged});
  final String prefKey;
  final String title;
  final String? subtitle;
  final Color? color;
  final IconData? icon;
  final bool fallback;
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final s = AppScope.of(context);
    return IosTile(
      leading: icon == null ? null : iconTile(color ?? Palette.tileGrey, icon!),
      title: Text(title),
      subtitle: subtitle == null ? null : Text(subtitle!, maxLines: 2, style: Tokens.caption.style),
      trailing: IosSwitch(
        key: Key('pref-$prefKey'),
        value: s.on(prefKey, fallback: fallback),
        activeTrackColor: paletteOf(context).accent,
        onChanged: (v) {
          s.setOn(prefKey, v);
          onChanged?.call(v);
        },
      ),
    );
  }
}

/// A row with a value picked on its own page (checkmark list).
class PrefChoice extends StatelessWidget {
  const PrefChoice(this.prefKey, {super.key, required this.title, required this.options, required this.fallback, this.color, this.icon, this.footer});
  final String prefKey;
  final String title;
  final List<(String, String)> options;
  final String fallback;
  final Color? color;
  final IconData? icon;
  final String? footer;

  @override
  Widget build(BuildContext context) {
    final s = AppScope.of(context);
    final now = s.pref(prefKey, fallback);
    final label = options.where((o) => o.$1 == now).firstOrNull?.$2 ?? options.first.$2;
    return NavRow(
      key: Key('choice-$prefKey'),
      color: color,
      icon: icon,
      title: title,
      value: label,
      page: (c) => ChoicePage(title: title, options: options, value: () => s.pref(prefKey, fallback), footer: footer, onPick: (v) => s.setPref(prefKey, v)),
    );
  }
}

/// One choice out of a few, iOS checkmark list.
class ChoicePage extends StatelessWidget {
  const ChoicePage({super.key, required this.title, required this.options, required this.value, required this.onPick, this.header, this.footer, this.card});
  final String title;

  /// Optional explanation card on top (v1 look).
  final Widget? card;
  final List<(String, String)> options;
  final String Function() value;
  final ValueChanged<String> onPick;
  final String? header;
  final String? footer;

  @override
  Widget build(BuildContext context) {
    AppScope.of(context); // rebuild when settings change
    final now = value();
    return SettingsScaffold(
      title: title,
      children: [
        ?card,
        group(context, header: header, footer: footer, [
          for (final (v, label) in options)
            IosTile(
              key: Key('pick-$v'),
              title: Text(label),
              trailing: v == now ? Icon(Ic.check, color: paletteOf(context).accent, size: 20) : null,
              onTap: () => onPick(v),
            ),
        ]),
      ],
    );
  }
}
