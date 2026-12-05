// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 가입 · 로그인 · 앱 잠금 look (Eric 2026-12-02, mockup 1 "유리 카드"):
// our colour behind iPhone glass. White text, glass cards, one white
// capsule button. Shared by auth_page.dart and lock_page.dart so the four
// screens stay one design.
import 'dart:ui' show ImageFilter;

import 'package:flutter/cupertino.dart';

import '../design/tokens.dart';
import 'common.dart';
import '../design/icons.dart';

const _white = Color(0xFFFFFFFF);

/// White text with the soft shadow, at [alpha].
TextStyle onGlass(TypeStyle t, {double alpha = 1, FontWeight? weight}) =>
    t.style.copyWith(color: _white.withValues(alpha: alpha), shadows: AuthGlass.textShadow, fontWeight: weight);

/// The coloured background with its two light spots, behind everything.
class GlassBackdrop extends StatelessWidget {
  const GlassBackdrop({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final accent = paletteOf(context).accent;
    return CupertinoPageScaffold(
      backgroundColor: accent,
      child: DecoratedBox(
        decoration: BoxDecoration(gradient: AuthGlass.sweep(accent)),
        child: Stack(
          fit: StackFit.expand,
          children: [
            for (final g in AuthGlass.spots(accent)) IgnorePointer(child: DecoratedBox(decoration: BoxDecoration(gradient: g))),
            child,
          ],
        ),
      ),
    );
  }
}

/// Frosted glass with the light edge. [radius] defaults to the card corner.
class Glass extends StatelessWidget {
  const Glass({super.key, required this.child, this.radius});
  final Widget child;
  final double? radius;

  @override
  Widget build(BuildContext context) {
    final r = BorderRadius.circular(radius ?? AuthGlass.cardRadius);
    return ClipRRect(
      borderRadius: r,
      child: BackdropFilter(
        filter: ImageFilter.blur(sigmaX: AuthGlass.blur / 2, sigmaY: AuthGlass.blur / 2),
        child: DecoratedBox(
          decoration: BoxDecoration(
            borderRadius: r,
            color: _white.withValues(alpha: AuthGlass.fill),
            border: Border.all(color: _white.withValues(alpha: AuthGlass.edge)),
            // The bright line along the top edge (iPhone glass).
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: const Alignment(0, -0.6),
              colors: [_white.withValues(alpha: AuthGlass.fill + 0.12), _white.withValues(alpha: AuthGlass.fill)],
            ),
          ),
          child: child,
        ),
      ),
    );
  }
}

/// A glass card of rows with thin lines between them.
class GlassCard extends StatelessWidget {
  const GlassCard({super.key, required this.rows});
  final List<Widget> rows;

  @override
  Widget build(BuildContext context) => Glass(
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (i, r) in rows.indexed) ...[
          if (i > 0)
            Padding(
              padding: EdgeInsets.only(left: Tokens.space[3]),
              child: Container(height: 0.5, color: _white.withValues(alpha: AuthGlass.line)),
            ),
          r,
        ],
      ],
    ),
  );
}

/// One row: a label on the left, a text field, something on the right.
class GlassField extends StatelessWidget {
  const GlassField({
    super.key,
    required this.label,
    required this.controller,
    required this.hint,
    this.fieldKey,
    this.secret = false,
    this.prefix,
    this.trailing,
    this.onChanged,
    this.onSubmitted,
    this.autofocus = false,
    this.action = TextInputAction.next,
    this.enabled = true,
  });
  final String label, hint;
  final TextEditingController controller;
  final Key? fieldKey;
  final bool secret, autofocus, enabled;
  final String? prefix;
  final Widget? trailing;
  final ValueChanged<String>? onChanged, onSubmitted;
  final TextInputAction action;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: AuthGlass.row,
    child: Row(
      children: [
        SizedBox(width: Tokens.space[3]),
        SizedBox(width: AuthGlass.labelWidth, child: Text(label, style: onGlass(Tokens.preview, weight: Tokens.semi))),
        Expanded(
          child: CupertinoTextField(
            key: fieldKey,
            controller: controller,
            placeholder: hint,
            obscureText: secret,
            autocorrect: false,
            enableSuggestions: !secret,
            autofocus: autofocus,
            enabled: enabled,
            textInputAction: action,
            onChanged: onChanged,
            onSubmitted: onSubmitted,
            prefix: prefix == null ? null : Text(prefix!, style: onGlass(Tokens.body, alpha: 0.8)),
            padding: EdgeInsets.symmetric(horizontal: Tokens.space[0], vertical: Tokens.space[2]),
            cursorColor: _white,
            style: onGlass(Tokens.body),
            placeholderStyle: Tokens.body.style.copyWith(color: _white.withValues(alpha: 0.6)),
            decoration: null,
          ),
        ),
        ?trailing,
        SizedBox(width: Tokens.space[3]),
      ],
    ),
  );
}

/// The white capsule button with our colour on it.
class WhiteButton extends StatelessWidget {
  const WhiteButton({super.key, required this.text, required this.onPressed, this.busy = false});
  final String text;
  final VoidCallback? onPressed;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final ink = AuthGlass.onWhite(paletteOf(context).accent);
    return SizedBox(
      height: AuthGlass.button,
      width: double.infinity,
      child: CupertinoButton(
        padding: EdgeInsets.zero,
        color: _white,
        disabledColor: _white.withValues(alpha: 0.7),
        borderRadius: BorderRadius.circular(Tokens.capsule),
        onPressed: busy ? null : onPressed,
        child: busy ? CupertinoActivityIndicator(color: ink) : Text(text, style: Tokens.body.style.copyWith(color: ink, fontWeight: Tokens.semi)),
      ),
    );
  }
}

/// A glass capsule button (QR, "또는" choices).
class GlassButton extends StatelessWidget {
  const GlassButton({super.key, required this.text, required this.onPressed, this.icon});
  final String text;
  final IconData? icon;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => CupertinoButton(
    padding: EdgeInsets.zero,
    minimumSize: Size.zero,
    onPressed: onPressed,
    child: Glass(
      radius: Tokens.capsule,
      child: SizedBox(
        height: AuthGlass.button,
        width: double.infinity,
        child: Row(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            if (icon != null) ...[Icon(icon, color: _white, size: Tokens.listIconSmall), SizedBox(width: Tokens.space[1])],
            Text(text, style: onGlass(Tokens.body, weight: Tokens.semi)),
          ],
        ),
      ),
    ),
  );
}

/// The round glass back button.
class AuthBack extends StatelessWidget {
  const AuthBack({super.key, required this.onPressed, required this.label, this.icon = Ic.back});
  final VoidCallback? onPressed;
  final String label;

  /// A cross on screens that close instead of going back.
  final IconData icon;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    label: label,
    child: CupertinoButton(
      key: const Key('auth-back'),
      padding: EdgeInsets.zero,
      minimumSize: Size.zero,
      onPressed: onPressed,
      child: Glass(
        radius: Tokens.capsule,
        child: SizedBox.square(dimension: AuthGlass.back, child: Icon(icon, color: _white, size: Tokens.closeIcon)),
      ),
    ),
  );
}

/// Content that scrolls, with the button kept 12pt above the keyboard.
class GlassLayout extends StatelessWidget {
  const GlassLayout({super.key, required this.body, required this.bottom});
  final List<Widget> body;
  final List<Widget> bottom;

  @override
  Widget build(BuildContext context) => SafeArea(
    child: Column(
      children: [
        Expanded(
          child: ListView(
            padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[2], Tokens.space[3], Tokens.space[3]),
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            children: body,
          ),
        ),
        Padding(
          padding: EdgeInsets.fromLTRB(Tokens.space[3], 0, Tokens.space[3], AuthGlass.aboveKeyboard),
          child: Column(mainAxisSize: MainAxisSize.min, children: bottom),
        ),
      ],
    ),
  );
}
