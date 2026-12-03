// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Sign-up and log-in (no phone number), in the glass look Eric picked on
// 2026-12-02 (mockup 1 "유리 카드"):
//   1. 부루미 아이디 (checked while typing) + 이름 + 초대 코드 (선택)
//   2. 비밀번호 + 한 번 더, with the strength bar and the rule shown up front
//   log-in: 아이디 + 비밀번호, or 내 폰으로 QR 연결.
import 'dart:async';

import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/features.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'auth_glass.dart';
import 'common.dart';
import 'ios_route.dart';
import 'link_pc.dart' show QrLoginPage;
import 'trust_ui.dart';

/// How strong a password is, 0 (too short) to 4.
int passwordStrength(String p) {
  if (p.length < 8) return 0;
  final letter = RegExp(r'[A-Za-z]').hasMatch(p), digit = RegExp(r'\d').hasMatch(p);
  final symbol = RegExp(r'[^A-Za-z0-9]').hasMatch(p);
  final cases = RegExp(r'[a-z]').hasMatch(p) && RegExp(r'[A-Z]').hasMatch(p);
  var s = 1;
  if (letter && digit) s++;
  if (p.length >= 12) s++;
  if (symbol || cases) s++;
  return s.clamp(1, 4);
}

class AuthPage extends StatefulWidget {
  const AuthPage({super.key});
  @override
  State<AuthPage> createState() => _AuthPageState();
}

enum _IdState { empty, checking, free, bad }

class _AuthPageState extends State<AuthPage> {
  bool signUp = true;

  /// Sign-up step: 0 = ID and name, 1 = password.
  int step = 0;
  bool busy = false;
  String? error;
  final id = TextEditingController(),
      name = TextEditingController(),
      pw = TextEditingController(),
      pw2 = TextEditingController(),
      invite = TextEditingController(),
      claim = TextEditingController();
  bool showPw = false;

  /// The ID while typing: free, or why not.
  _IdState idState = _IdState.empty;
  String? idWhy;
  Timer? _idTimer;
  int _idCheck = 0;

  /// The ID is held for its owner or for sale: offer the code field.
  bool reservedId = false, showClaim = false;

  static bool goodPassword(String p) => p.length >= 8 && RegExp(r'[A-Za-z]').hasMatch(p) && RegExp(r'\d').hasMatch(p);

  /// v2 ID rule (Eric 2026-12-02 "v2 규칙 그대로"): a-z, 0-9, . _ - ;
  /// starts with a letter or digit; 5-32 long. 2-4 letter IDs are held
  /// by us and open only with a code we sent.
  static final _idShape = RegExp(r'^[a-z0-9][a-z0-9._-]{1,31}$');
  static const minId = 5;

  @override
  void dispose() {
    _idTimer?.cancel();
    for (final c in [id, name, pw, pw2, invite, claim]) {
      c.dispose();
    }
    super.dispose();
  }

  String get typedId => id.text.trim().toLowerCase();

  void idChanged(String _) {
    _idTimer?.cancel();
    setState(() {
      error = null;
      idState = typedId.isEmpty ? _IdState.empty : _IdState.checking;
      idWhy = null;
      reservedId = false;
    });
    if (typedId.isEmpty) return;
    _idTimer = Timer(const Duration(milliseconds: 450), checkId);
  }

  /// Checks the ID: shape here, then the server's reserved names and
  /// look-alikes. True = it can be taken.
  Future<bool> checkId() async {
    final l = L.of(context);
    final state = AppScope.of(context);
    final mine = ++_idCheck;
    final v = typedId;
    void bad(String why, {bool held = false}) {
      if (mounted && mine == _idCheck) {
        setState(() {
          idState = _IdState.bad;
          idWhy = why;
          reservedId = held;
        });
      }
    }

    if (v.isEmpty) return false;
    if (!_idShape.hasMatch(v)) {
      bad(l.idRule);
      return false;
    }
    final hasCode = showClaim && claim.text.trim().isNotEmpty;
    if (v.length < minId && !hasCode) {
      bad(l.authIdShort, held: true);
      return false;
    }
    // Adding an account: one that is already on this phone can't come twice.
    final here = state.accounts?.list.any((e) => e.userId.split(':').first.toLowerCase() == '@$v') ?? false;
    if (here) {
      bad(l.accountsAlready);
      return false;
    }
    String why = '';
    try {
      why = await state.backend.nameCheck(v);
    } catch (_) {}
    if (!mounted || mine != _idCheck) return false;
    if (why.isNotEmpty && !(hasCode && (why == 'reserved_owner' || why == 'reserved_sale'))) {
      bad(nameRefusal(l, why, id: true), held: why == 'reserved_owner' || why == 'reserved_sale');
      return false;
    }
    setState(() {
      idState = _IdState.free;
      idWhy = null;
    });
    return true;
  }

  Future<void> next() async {
    final l = L.of(context);
    if (typedId.isEmpty) return setState(() => error = l.fieldRequired);
    setState(() => busy = true);
    try {
      // 예약 아이디: the real owner (or buyer) got a code from us.
      if (showClaim && claim.text.trim().isNotEmpty) {
        try {
          await AppScope.of(context).backend.claimOpen(typedId, claim.text.trim());
        } catch (_) {
          if (mounted) setState(() => error = l.claimCodeWrong);
          return;
        }
      }
      if (!mounted) return;
      if (await checkId() && mounted) {
        // A fresh password step every time (Eric 12-02: coming back, the
        // old password was still there; it is typed again).
        pw.clear();
        pw2.clear();
        setState(() {
          step = 1;
          error = null;
          showPw = false;
        });
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> submit() async {
    final l = L.of(context);
    final state = AppScope.of(context);
    if (typedId.isEmpty || pw.text.isEmpty) return setState(() => error = l.fieldRequired);
    if (signUp && !goodPassword(pw.text)) return setState(() => error = l.passwordRule);
    if (signUp && pw.text != pw2.text) return setState(() => error = l.authPwMismatch);
    // Adding an account: one that is already on this phone can't come twice.
    final here = state.accounts?.list.any((e) => e.userId.split(':').first.toLowerCase() == '@$typedId') ?? false;
    if (here) return setState(() => error = l.accountsAlready);
    setState(() {
      busy = true;
      error = null;
    });
    try {
      if (signUp) {
        await state.register(typedId, pw.text, invite.text.trim().isEmpty ? null : invite.text.trim(), name: name.text.trim());
      } else {
        await state.login(typedId, pw.text);
      }
    } on AccountAlreadyHere {
      return;
    } catch (e) {
      // New engine: a new device comes in from my phone by QR, never by
      // password (the keys stay on my phones).
      final t = e.toString();
      final idProblem = signUp && (t.contains('delivery server said 403') || t.contains('delivery server said 400'));
      // 비밀번호 로그인 (new engine): wrong (a warning before the last
      // try), locked after 10, or an account with no password log-in yet.
      final left = int.tryParse(RegExp(r'wrong password \((\d+) tries left\)').firstMatch(t)?.group(1) ?? '');
      final why = switch (t) {
        _ when !signUp && left != null => left == 1 ? l.authLoginLastTry : l.authLoginWrong,
        _ when !signUp && t.contains('log-in locked') => l.authLoginLocked,
        _ when !signUp && t.contains('QR link') => l.loginUseQr,
        // New engine's server: 403 held-back ID, 400 ID rule, 429 too many.
        _ when signUp && t.contains('delivery server said 403') => l.idReservedRefused,
        _ when signUp && t.contains('delivery server said 400') => l.idRule,
        _ when signUp && t.contains('delivery server said 429') => l.signupTooMany,
        _ => l.somethingWrong,
      };
      if (mounted) {
        setState(() {
          error = why;
          // The ID was the problem: back to the step where it is typed.
          if (idProblem) {
            step = 0;
            idState = _IdState.bad;
            idWhy = why;
          }
        });
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  void switchMode() => setState(() {
    signUp = !signUp;
    step = 0;
    error = null;
    reservedId = showClaim = false;
    pw.clear();
    pw2.clear();
  });

  Widget errorLine(String text) => Padding(
    padding: EdgeInsets.only(top: Tokens.space[2]),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Icon(CupertinoIcons.exclamationmark_circle_fill, color: Color(0xFFFFFFFF), size: 18),
        SizedBox(width: Tokens.space[1]),
        Expanded(
          child: Text(
            text,
            key: const Key('auth-error'),
            style: onGlass(Tokens.caption, weight: Tokens.semi),
          ),
        ),
      ],
    ),
  );

  Widget link(String text, VoidCallback? onPressed, {Key? key}) => CupertinoButton(
    key: key,
    padding: EdgeInsets.symmetric(vertical: Tokens.space[2]),
    minimumSize: Size.zero,
    onPressed: onPressed,
    child: Text(text, style: onGlass(Tokens.preview, weight: Tokens.semi)),
  );

  Widget eye() => CupertinoButton(
    padding: EdgeInsets.zero,
    minimumSize: const Size.square(32),
    onPressed: () => setState(() => showPw = !showPw),
    child: Semantics(
      label: L.of(context).authShowPassword,
      child: Icon(showPw ? CupertinoIcons.eye_slash : CupertinoIcons.eye, color: const Color(0xFFFFFFFF), size: 20),
    ),
  );

  List<Widget> header({required String title, String? sub, bool logo = false, VoidCallback? back}) {
    final l = L.of(context);
    final adding = AppScope.of(context).accounts?.adding ?? false;
    return [
      SizedBox(
        height: AuthGlass.back,
        child: Row(
          children: [
            if (back != null) AuthBack(onPressed: busy ? null : back, label: l.authBack),
            // "계정 추가" came here: a way back to the account I was using.
            if (back == null && adding)
              CupertinoButton(
                key: const Key('auth-cancel-add'),
                padding: EdgeInsets.zero,
                minimumSize: Size.zero,
                onPressed: busy ? null : () => AppScope.of(context).accounts?.cancelAdd(),
                child: Text(l.cancel, style: onGlass(Tokens.body)),
              ),
          ],
        ),
      ),
      SizedBox(height: Tokens.space[3]),
      if (logo) ...[
        Align(
          alignment: Alignment.centerLeft,
          child: Image.asset('assets/brand/symbol_green.png', width: AuthGlass.logo, color: const Color(0xFFFFFFFF), colorBlendMode: BlendMode.srcIn),
        ),
        SizedBox(height: Tokens.space[3]),
      ],
      Text(title, style: onGlass(logo ? Tokens.largeTitle : Tokens.screenTitle)),
      if (sub != null) ...[SizedBox(height: Tokens.space[1]), Text(sub, style: onGlass(Tokens.preview, alpha: 0.9))],
      SizedBox(height: Tokens.space[4]),
    ];
  }

  Widget idTrailing() => switch (idState) {
    _IdState.checking => const CupertinoActivityIndicator(color: Color(0xFFFFFFFF), radius: 8),
    _IdState.free => const Icon(CupertinoIcons.checkmark_circle_fill, key: Key('auth-id-free'), color: Color(0xFFFFFFFF), size: 22),
    _IdState.bad => Icon(CupertinoIcons.xmark_circle_fill, color: const Color(0xFFFFFFFF).withValues(alpha: 0.85), size: 22),
    _IdState.empty => const SizedBox.shrink(),
  };

  Widget about(String label, String text) => Text.rich(
    TextSpan(
      children: [
        TextSpan(
          text: '$label: ',
          style: onGlass(Tokens.caption, weight: Tokens.semi),
        ),
        TextSpan(text: text, style: onGlass(Tokens.caption, alpha: 0.9)),
      ],
    ),
  );

  Widget stepId() {
    final l = L.of(context);
    return GlassLayout(
      body: [
        ...header(title: l.authStartTitle, sub: l.authStartSub, logo: true),
        GlassCard(
          rows: [
            GlassField(
              label: l.authIdLabel,
              controller: id,
              hint: l.authIdHint,
              prefix: '@',
              fieldKey: const Key('auth-id'),
              onChanged: idChanged,
              trailing: idTrailing(),
            ),
            GlassField(label: l.authNameLabel, controller: name, hint: l.authNameHint, fieldKey: const Key('auth-name'), onSubmitted: (_) => next()),
          ],
        ),
        SizedBox(height: Tokens.space[2]),
        Padding(
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[1]),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (idState == _IdState.free)
                Padding(
                  padding: EdgeInsets.only(bottom: Tokens.space[1]),
                  child: Text(
                    l.authIdFree(typedId),
                    key: const Key('auth-id-ok'),
                    style: onGlass(Tokens.caption, weight: Tokens.semi),
                  ),
                ),
              if (idState == _IdState.bad && idWhy != null)
                Padding(
                  padding: EdgeInsets.only(bottom: Tokens.space[1]),
                  child: errorLine(idWhy!),
                ),
              about(l.authIdLabel, l.authIdAbout),
              SizedBox(height: Tokens.space[1]),
              about(l.authNameLabel, l.authNameAbout),
            ],
          ),
        ),
        // A held ID: its owner types the code we sent them.
        if (reservedId || showClaim) ...[
          if (!showClaim)
            Align(
              alignment: Alignment.centerLeft,
              child: link(l.claimHaveCode, () => setState(() => showClaim = true), key: const Key('auth-claim-open')),
            )
          else ...[
            SizedBox(height: Tokens.space[3]),
            GlassCard(
              rows: [GlassField(label: l.authClaimLabel, controller: claim, hint: l.claimCodeHint, fieldKey: const Key('auth-claim'))],
            ),
            Padding(
              padding: EdgeInsets.fromLTRB(Tokens.space[1], Tokens.space[1], Tokens.space[1], 0),
              child: Text(l.claimCodeHelp, style: onGlass(Tokens.caption, alpha: 0.9)),
            ),
          ],
        ],
        SizedBox(height: Tokens.space[3]),
        GlassCard(
          rows: [
            GlassField(
              label: l.signUpInvite,
              controller: invite,
              hint: l.authInviteHint,
              fieldKey: const Key('auth-invite'),
              action: TextInputAction.done,
              onSubmitted: (_) => next(),
            ),
          ],
        ),
        if (error != null) errorLine(error!),
      ],
      bottom: [
        WhiteButton(key: const Key('auth-next'), text: l.authNext, busy: busy, onPressed: next),
        link(l.haveAccount, busy ? null : switchMode, key: const Key('auth-switch')),
      ],
    );
  }

  Widget stepPassword() {
    final l = L.of(context);
    final s = passwordStrength(pw.text);
    final ink = AuthGlass.onWhite(paletteOf(context).accent);
    final match = pw2.text.isNotEmpty && pw2.text == pw.text;
    Widget check(bool ok, String text, {bool tip = false}) => Padding(
      padding: EdgeInsets.symmetric(vertical: Tokens.space[0] + 2),
      child: Row(
        children: [
          Icon(
            tip ? CupertinoIcons.sparkles : (ok ? CupertinoIcons.checkmark_circle_fill : CupertinoIcons.circle),
            color: const Color(0xFFFFFFFF).withValues(alpha: ok || tip ? 1 : 0.6),
            size: 18,
          ),
          SizedBox(width: Tokens.space[1]),
          Expanded(
            child: Text(text, style: onGlass(Tokens.preview, alpha: ok || tip ? 1 : 0.75)),
          ),
        ],
      ),
    );
    return GlassLayout(
      body: [
        ...header(
          title: l.authPwTitle,
          sub: l.authPwSub(typedId),
          back: () => setState(() {
            step = 0;
            error = null;
            pw.clear();
            pw2.clear();
          }),
        ),
        GlassCard(
          rows: [
            GlassField(
              label: l.signUpPassword,
              controller: pw,
              hint: l.authRuleLength,
              secret: !showPw,
              autofocus: true,
              fieldKey: const Key('auth-pw'),
              onChanged: (_) => setState(() => error = null),
              trailing: eye(),
            ),
            GlassField(
              label: l.authPwAgain,
              controller: pw2,
              hint: l.authPwAgainHint,
              secret: !showPw,
              fieldKey: const Key('auth-pw2'),
              action: TextInputAction.done,
              onChanged: (_) => setState(() => error = null),
              onSubmitted: (_) => submit(),
              trailing: match ? const Icon(CupertinoIcons.checkmark_circle_fill, key: Key('auth-pw-match'), color: Color(0xFFFFFFFF), size: 22) : null,
            ),
          ],
        ),
        SizedBox(height: Tokens.space[3]),
        // 비밀번호 강도, live while typing.
        Padding(
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[1]),
          child: Row(
            children: [
              Text(l.authStrength, style: onGlass(Tokens.preview, weight: Tokens.semi)),
              const Spacer(),
              if (pw.text.isNotEmpty)
                Container(
                  key: Key('auth-strength-$s'),
                  padding: EdgeInsets.symmetric(horizontal: Tokens.space[2], vertical: 2),
                  decoration: BoxDecoration(color: const Color(0xFFFFFFFF), borderRadius: BorderRadius.circular(Tokens.capsule)),
                  child: Text(
                    [l.authStrength0, l.authStrength1, l.authStrength2, l.authStrength3, l.authStrength4][s],
                    style: Tokens.caption.style.copyWith(color: ink, fontWeight: Tokens.semi),
                  ),
                ),
            ],
          ),
        ),
        SizedBox(height: Tokens.space[1]),
        Padding(
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[1]),
          child: Row(
            children: [
              for (var i = 0; i < AuthGlass.strengthParts; i++) ...[
                if (i > 0) SizedBox(width: Tokens.space[0]),
                Expanded(
                  child: AnimatedContainer(
                    duration: const Duration(milliseconds: 180),
                    height: AuthGlass.strengthBar,
                    decoration: BoxDecoration(
                      color: const Color(0xFFFFFFFF).withValues(alpha: i < s ? 1 : AuthGlass.line),
                      borderRadius: BorderRadius.circular(Tokens.capsule),
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
        SizedBox(height: Tokens.space[3]),
        // The rule up front, ticked as it is met.
        Glass(
          child: Padding(
            padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[2]),
            child: Column(
              children: [
                check(pw.text.length >= 8, l.authRuleLength),
                check(RegExp(r'[A-Za-z]').hasMatch(pw.text), l.authRuleLetter),
                check(RegExp(r'\d').hasMatch(pw.text), l.authRuleDigit),
                check(false, l.authRuleSpecial, tip: true),
              ],
            ),
          ),
        ),
        if (error != null) errorLine(error!),
      ],
      bottom: [
        WhiteButton(key: const Key('auth-submit'), text: l.signUpButton, busy: busy, onPressed: goodPassword(pw.text) && match ? submit : null),
        SizedBox(height: Tokens.space[2]),
      ],
    );
  }

  Widget logIn() {
    final l = L.of(context);
    return GlassLayout(
      body: [
        ...header(title: l.logInTitle, sub: l.authLoginSub, logo: true),
        GlassCard(
          rows: [
            GlassField(label: l.signUpId, controller: id, hint: l.signUpId, prefix: '@', fieldKey: const Key('auth-id')),
            GlassField(
              label: l.signUpPassword,
              controller: pw,
              hint: l.signUpPassword,
              secret: !showPw,
              fieldKey: const Key('auth-pw'),
              action: TextInputAction.done,
              onSubmitted: (_) => submit(),
              trailing: eye(),
            ),
          ],
        ),
        if (error != null) errorLine(error!),
        // QR로 PC 연결 (tip 78): a new device comes in from my phone.
        if (Features.loginSafety) ...[
          SizedBox(height: Tokens.space[3]),
          Row(
            children: [
              Expanded(child: Container(height: 0.5, color: const Color(0xFFFFFFFF).withValues(alpha: 0.5))),
              Padding(
                padding: EdgeInsets.symmetric(horizontal: Tokens.space[2]),
                child: Text(l.authOr, style: onGlass(Tokens.caption, alpha: 0.9)),
              ),
              Expanded(child: Container(height: 0.5, color: const Color(0xFFFFFFFF).withValues(alpha: 0.5))),
            ],
          ),
          SizedBox(height: Tokens.space[3]),
          GlassButton(
            key: const Key('auth-qr'),
            icon: CupertinoIcons.qrcode,
            text: l.authQrButton,
            onPressed: busy ? null : () => Navigator.of(context).push(IosPageRoute(builder: (_) => const QrLoginPage())),
          ),
          SizedBox(height: Tokens.space[1]),
          Text(l.authQrNote, textAlign: TextAlign.center, style: onGlass(Tokens.caption, alpha: 0.9)),
        ],
      ],
      // The button sits above the keyboard like sign-up's (Eric 12-02: in
      // the scrolling part it was cut in half when the keyboard was up).
      bottom: [
        WhiteButton(key: const Key('auth-submit'), text: l.logInButton, busy: busy, onPressed: submit),
        link(l.noAccount, busy ? null : switchMode, key: const Key('auth-switch')),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => GlassBackdrop(child: !signUp ? logIn() : (step == 0 ? stepId() : stepPassword()));
}
