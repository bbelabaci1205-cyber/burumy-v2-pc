// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 들어오기 전 퀴즈 (Eric 2026-12-05, "좀 이쁘게"): what someone sees after
// tapping a group's link when its admins switched the join helper on.
//
// The app's plain look (Eric 12-05: green glass was "too green, AI"; and
// "too tall": one group in the middle, button right under the card): rules to agree to (if the admins wrote any),
// then one question per card. Quiz picks are checked on this phone at once
// (right = white with a check, wrong = red shake + "다시 골라 보세요");
// three wrong picks rest the quiz for 30 s (then 1, 2, 4 min). All right:
// the request goes out and an admin's phone lets the person in within
// seconds (the server never sees the answers: they go sealed to the room).
// Success = big 3D party emoji over our scattering dust.
//
// [preview]: admins try their own quiz (right answers known here, nothing
// is sent).
import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:clock/clock.dart';
import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../design/icons.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'glass.dart';
import 'chat_page.dart';
import 'common.dart';
import 'emoji_art.dart';
import 'message_sheets.dart' show SheetDrag;
import 'wide.dart';

const _white = Color(0xFFFFFFFF);

/// Text in the app's own colours (Eric 12-05: "too green, AI-feeling" →
/// plain background, white cards, green only for right answers and the
/// button). alpha < 1 = the quieter grey.
TextStyle _t(BuildContext context, TypeStyle t, {double alpha = 1, FontWeight? weight}) {
  final p = paletteOf(context);
  return t.style.copyWith(color: alpha < 1 ? p.secondaryLabel : p.label, fontWeight: weight);
}

/// Choice / field fill inside a card (iOS secondary grouped fill; one
/// step lighter in the dark sheet, whose cards are lifted grey).
Color _fill(BuildContext context) {
  if (!paletteOf(context).dark) return const Color(0xFFF2F2F7);
  return _InSheet.on(context) ? const Color(0xFF3A3A3C) : const Color(0xFF2C2C2E);
}

/// A card's colour: white, or in the dark sheet the lifted grey.
Color _cardColor(BuildContext context) {
  final p = paletteOf(context);
  return p.dark && _InSheet.on(context) ? const Color(0xFF2C2C2E) : p.card;
}

/// Marks what is drawn inside [JoinSheet].
class _InSheet extends InheritedWidget {
  const _InSheet({required super.child});
  static bool on(BuildContext context) => context.dependOnInheritedWidgetOfExactType<_InSheet>() != null;

  @override
  bool updateShouldNotify(_InSheet old) => false;
}

/// Opens [child] in the card that comes up from the bottom (Eric 12-05:
/// "밑에서 올라오는 카드"): the link's summary, then the quiz, in one sheet.
Future<T?> showJoinSheet<T>(BuildContext context, Widget child) => showCupertinoModalPopup<T>(
  context: context,
  useRootNavigator: !Wide.on,
  builder: (_) => JoinSheet(child: child),
);

/// The join card from the bottom: rounded, a grabber, drag down to close;
/// grows and shrinks smoothly as what is inside changes.
class JoinSheet extends StatelessWidget {
  const JoinSheet({super.key, required this.child});
  final Widget child;

  static Color background(BuildContext context) {
    final p = paletteOf(context);
    return p.dark ? const Color(0xFF1C1C1E) : p.background;
  }

  @override
  Widget build(BuildContext context) {
    final mq = MediaQuery.of(context);
    final keyboard = mq.viewInsets.bottom;
    final double bottom = math.max(keyboard + 10, mq.padding.bottom > 0 ? mq.padding.bottom : 10);
    return _InSheet(
      child: SheetDrag(
        child: Padding(
          padding: EdgeInsets.fromLTRB(10, 0, 10, bottom),
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: math.max(0.0, mq.size.height - mq.padding.top - bottom - QuizLook.sheetGap)),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(QuizLook.sheetRadius),
              child: ColoredBox(
                color: background(context),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.only(top: 6),
                      child: Center(
                        child: Container(
                          width: 36,
                          height: 5,
                          decoration: BoxDecoration(
                            color: paletteOf(context).secondaryLabel.withValues(alpha: 0.35),
                            borderRadius: BorderRadius.circular(Tokens.capsule),
                          ),
                        ),
                      ),
                    ),
                    Flexible(
                      child: AnimatedSize(
                        duration: Duration(milliseconds: MediaQuery.disableAnimationsOf(context) ? 0 : 280),
                        curve: Curves.easeOutCubic,
                        alignment: Alignment.bottomCenter,
                        child: child,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The sheet's top row: close on the left, [center] in the middle.
class JoinSheetTop extends StatelessWidget {
  const JoinSheetTop({super.key, this.center, this.trailing});
  final Widget? center, trailing;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.fromLTRB(Tokens.space[2], 2, Tokens.space[2], 0),
    child: Row(
      children: [
        GlassCircle(
          key: const Key('sheet-close'),
          size: QuizLook.side,
          onTap: () => Navigator.of(context).pop(),
          child: GlassCircle.icon(context, Ic.close, size: Tokens.closeIcon),
        ),
        SizedBox(width: Tokens.space[3]),
        Expanded(child: center ?? const SizedBox()),
        SizedBox(width: Tokens.space[3]),
        SizedBox(width: QuizLook.side, child: trailing),
      ],
    ),
  );
}

/// A plain card (iOS inset grouped look).
class _Card extends StatelessWidget {
  const _Card({required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(color: _cardColor(context), borderRadius: BorderRadius.circular(QuizLook.cardRadius)),
    child: child,
  );
}

/// The one capsule button in our colour.
class _Button extends StatelessWidget {
  const _Button({super.key, required this.text, required this.onPressed});
  final String text;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return SizedBox(
      height: QuizLook.button,
      width: double.infinity,
      child: CupertinoButton(
        padding: EdgeInsets.zero,
        color: p.accent,
        disabledColor: p.accent.withValues(alpha: 0.35),
        borderRadius: BorderRadius.circular(Tokens.capsule),
        onPressed: onPressed,
        child: Text(
          text,
          style: Tokens.body.style.copyWith(color: p.onAccent, fontWeight: Tokens.semi),
        ),
      ),
    );
  }
}

/// Wrong picks per link in this app run (a reopened quiz keeps resting).
class _Tries {
  int wrong = 0;
  int rests = 0;
  DateTime? until;
}

final _tries = <String, _Tries>{};

class JoinQuizPage extends StatefulWidget {
  const JoinQuizPage({
    super.key,
    required this.kind,
    required this.code,
    required this.name,
    required this.questions,
    this.terms = '',
    this.channel = false,
    this.preview = false,
    this.photo,
    this.sheet = false,
  });
  final String kind;
  final String code;
  final String name;
  final bool channel;
  final List<GateQuestion> questions;

  /// Rules to agree to first ('' = none).
  final String terms;

  /// Admins trying their own quiz: checked here, nothing sent.
  final bool preview;
  final Uint8List? photo;

  /// Drawn inside [JoinSheet] (no page around it).
  final bool sheet;

  /// Wrong picks before a rest, and the first rest.
  static const wrongMax = 3;
  static const firstRest = Duration(seconds: 30);
  static const longestRest = Duration(minutes: 4);

  @override
  State<JoinQuizPage> createState() => _JoinQuizPageState();
}

class _JoinQuizPageState extends State<JoinQuizPage> {
  /// -1 = the rules, then 0..n-1 the questions.
  late int step = widget.terms.trim().isEmpty ? 0 : -1;
  bool agreed = false;
  late final answers = List<String>.filled(widget.questions.length, '');
  final written = TextEditingController();

  /// Choice picked on this step and whether it was right (null = checking).
  int? picked;
  bool? right;

  /// Bumped on each wrong pick (shakes the card).
  int shakes = 0;

  /// '', 'sending', 'in', 'no', 'waiting', 'failed'.
  String result = '';
  String roomId = '';
  Timer? tick;

  _Tries get tries => _tries.putIfAbsent('${widget.kind}:${widget.code}', _Tries.new);
  Duration get rest {
    final u = tries.until;
    if (u == null) return Duration.zero;
    final left = u.difference(clock.now());
    return left.isNegative ? Duration.zero : left;
  }

  bool get hasTerms => widget.terms.trim().isNotEmpty;
  int get total => widget.questions.length + (hasTerms ? 1 : 0);
  int get place => step + (hasTerms ? 1 : 0);
  GateQuestion? get q => step >= 0 && step < widget.questions.length ? widget.questions[step] : null;

  @override
  void initState() {
    super.initState();
    if (rest > Duration.zero) startRest();
    // Agreeing to rules only, no questions: the rules card is all there is.
  }

  @override
  void dispose() {
    tick?.cancel();
    written.dispose();
    super.dispose();
  }

  void startRest() {
    tick?.cancel();
    tick = Timer.periodic(const Duration(seconds: 1), (t) {
      if (!mounted) return t.cancel();
      if (rest == Duration.zero) {
        t.cancel();
        setState(() {
          picked = null;
          right = null;
        });
      } else {
        setState(() {});
      }
    });
  }

  Future<void> pick(int i) async {
    if (right == true || rest > Duration.zero || (picked == i && right == null)) return;
    setState(() {
      picked = i;
      right = null;
    });
    final a = List.of(answers)..[step] = '$i';
    bool? ok;
    if (widget.preview) {
      await Future<void>.delayed(const Duration(milliseconds: 220));
      ok = q!.right == i;
    } else {
      try {
        ok = (await AppScope.read(context).backend.gateCheck(widget.kind, widget.code, a))[step];
      } catch (_) {
        ok = null;
      }
    }
    if (!mounted || picked != i) return;
    if (ok != true) {
      final t = tries;
      t.wrong++;
      if (t.wrong >= JoinQuizPage.wrongMax) {
        final secs = math.min(JoinQuizPage.firstRest.inSeconds * (1 << t.rests), JoinQuizPage.longestRest.inSeconds);
        t
          ..wrong = 0
          ..rests += 1
          ..until = clock.now().add(Duration(seconds: secs));
        startRest();
      }
      setState(() {
        right = false;
        shakes++;
      });
      return;
    }
    setState(() => right = true);
    answers[step] = '$i';
    await Future<void>.delayed(const Duration(milliseconds: 650));
    if (mounted) next();
  }

  void next() {
    if (q != null && !q!.quiz) answers[step] = written.text.trim();
    if (step + 1 < widget.questions.length) {
      setState(() {
        step++;
        picked = null;
        right = null;
        written.clear();
      });
    } else {
      send();
    }
  }

  Future<void> send() async {
    if (widget.preview) {
      setState(() => result = 'sending');
      await Future<void>.delayed(const Duration(milliseconds: 600));
      if (mounted) setState(() => result = 'in');
      return;
    }
    final s = AppScope.read(context);
    setState(() => result = 'sending');
    try {
      final (room, asked) = await s.backend.joinLinkWith(widget.kind, widget.code, answers);
      roomId = room;
      var state = asked ? 'waiting' : 'in';
      // An admin's phone answers within seconds when one is on; wait a bit.
      for (var i = 0; i < 15 && state == 'waiting'; i++) {
        await Future<void>.delayed(Duration(milliseconds: i == 0 ? 300 : 1200));
        if (i % 3 == 2) await s.refresh().catchError((_) {});
        state = await s.backend.knockState(room);
      }
      if (state == 'in') await s.refresh();
      if (mounted) setState(() => result = state == 'unknown' ? 'waiting' : state);
    } catch (_) {
      if (mounted) setState(() => result = 'failed');
    }
  }

  Future<void> open() async {
    final nav = Navigator.of(context);
    final title = widget.name;
    nav.pop();
    if (context.mounted) await openChat(context, roomId, title);
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final reduce = MediaQuery.disableAnimationsOf(context);
    final Widget card;
    final (String, VoidCallback?)? button;
    if (result.isNotEmpty) {
      card = _Result(key: Key('quiz-result-$result'), result: result, name: widget.name, channel: widget.channel, preview: widget.preview);
      button = switch (result) {
        'in' when widget.preview => (l.close, () => Navigator.of(context).pop()),
        'in' => (widget.channel ? l.gateGoToChannel : l.gateGoToGroup, open),
        'sending' => null,
        _ => (l.close, () => Navigator.of(context).pop()),
      };
    } else if (step < 0) {
      card = _TermsCard(key: const Key('quiz-terms'), terms: widget.terms.trim(), agreed: agreed, onAgree: (v) => setState(() => agreed = v));
      button = (
        widget.questions.isEmpty ? l.jqAgreeAndJoin : l.jqAgreeAndStart,
        agreed ? () => widget.questions.isEmpty ? send() : setState(() => step = 0) : null,
      );
    } else {
      final qq = q!;
      card = _QuestionCard(
        key: Key('quiz-card-$step'),
        place: step + 1,
        total: widget.questions.length,
        q: qq,
        picked: picked,
        right: right,
        shakes: shakes,
        rest: rest,
        written: written,
        onPick: pick,
        onWrite: () => setState(() {}),
      );
      button = qq.quiz
          ? null
          : (
              step + 1 < widget.questions.length ? l.next : (AppScope.read(context).backend.gateOnPhones ? l.jqJoin : l.gateSend),
              written.text.trim().isEmpty ? null : next,
            );
    }
    final intro = switch ((hasTerms, widget.questions.length)) {
      (true, 0) => l.jqIntroTerms,
      (_, final n) => l.jqIntro(n),
    };
    final progress = _Progress(total: total, at: result.isNotEmpty ? total : place, key: const Key('quiz-progress'));
    final tag = widget.preview
        ? Text(
            l.jqPreviewTag,
            textAlign: TextAlign.center,
            style: _t(context, Tokens.caption, weight: Tokens.semi),
          )
        : null;
    // Everything in one group (Eric 12-05: "too long top to bottom"): the
    // button sits right under the card.
    final group = Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (result.isEmpty) ...[_Header(name: widget.name, photo: widget.photo, line: intro), SizedBox(height: Tokens.space[3])],
        AnimatedSwitcher(
          duration: Duration(milliseconds: reduce ? 0 : 320),
          switchInCurve: Curves.easeOutCubic,
          switchOutCurve: Curves.easeInCubic,
          transitionBuilder: (child, a) => FadeTransition(
            opacity: a,
            child: SlideTransition(
              position: Tween(begin: const Offset(0.08, 0), end: Offset.zero).animate(a),
              child: child,
            ),
          ),
          child: card,
        ),
        if (button != null) ...[SizedBox(height: Tokens.space[3]), _Button(key: const Key('quiz-go'), text: button.$1, onPressed: button.$2)],
        if (result.isEmpty) ...[
          SizedBox(height: Tokens.space[2]),
          Text(
            widget.preview ? l.jqPreviewNote : (AppScope.read(context).backend.gateOnPhones ? l.jqPrivacy : l.gateAnswersSeenBy),
            key: const Key('quiz-privacy'),
            textAlign: TextAlign.center,
            style: _t(context, Tokens.caption, alpha: 0.85),
          ),
        ],
      ],
    );
    if (widget.sheet) {
      return Column(
        key: const Key('quiz-sheet'),
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          JoinSheetTop(center: progress, trailing: tag),
          Flexible(
            child: SingleChildScrollView(
              keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
              padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[3], Tokens.space[3], Tokens.space[2]),
              child: group,
            ),
          ),
        ],
      );
    }
    return CupertinoPageScaffold(
      backgroundColor: paletteOf(context).background,
      child: SafeArea(
        child: Column(
          children: [
            Padding(
              padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[1], Tokens.space[3], 0),
              child: Row(
                children: [
                  const GlassBack(close: true),
                  SizedBox(width: Tokens.space[3]),
                  Expanded(child: progress),
                  SizedBox(width: Tokens.space[3]),
                  SizedBox(width: QuizLook.side, child: tag),
                ],
              ),
            ),
            Expanded(
              child: LayoutBuilder(
                builder: (context, box) => SingleChildScrollView(
                  keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
                  padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[3]),
                  child: ConstrainedBox(
                    constraints: BoxConstraints(minHeight: box.maxHeight - Tokens.space[3] * 2),
                    child: Center(child: group),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// One thin white capsule per step; done ones full, the rest faint.
class _Progress extends StatelessWidget {
  const _Progress({super.key, required this.total, required this.at});
  final int total;
  final int at;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      for (var i = 0; i < total; i++) ...[
        if (i > 0) SizedBox(width: Tokens.space[0] + 2),
        Expanded(
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 300),
            height: QuizLook.bar,
            decoration: BoxDecoration(
              color: i < at ? paletteOf(context).accent : (i == at ? paletteOf(context).accent.withValues(alpha: 0.4) : paletteOf(context).separator),
              borderRadius: BorderRadius.circular(Tokens.capsule),
            ),
          ),
        ),
      ],
    ],
  );
}

/// The group's photo, name and what's asked.
class _Header extends StatelessWidget {
  const _Header({required this.name, required this.line, this.photo});
  final String name, line;
  final Uint8List? photo;

  @override
  Widget build(BuildContext context) => Column(
    children: [
      Avatar(name: name, size: QuizLook.avatar, squircle: true, photo: photo),
      SizedBox(height: Tokens.space[2]),
      Text(
        name,
        key: const Key('quiz-name'),
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
        textAlign: TextAlign.center,
        style: _t(context, Tokens.cardTitle, weight: Tokens.semi),
      ),
      SizedBox(height: Tokens.nameToSub),
      Text(line, textAlign: TextAlign.center, style: _t(context, Tokens.preview, alpha: 0.85)),
    ],
  );
}

/// The room's rules and the agree check.
class _TermsCard extends StatelessWidget {
  const _TermsCard({super.key, required this.terms, required this.agreed, required this.onAgree});
  final String terms;
  final bool agreed;
  final ValueChanged<bool> onAgree;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return _Card(
      child: Padding(
        padding: EdgeInsets.all(QuizLook.pad),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                const BigEmojiArt('🤝', size: QuizLook.titleEmoji),
                SizedBox(width: Tokens.space[2]),
                Text(l.jqTermsTitle, style: _t(context, Tokens.body, weight: Tokens.semi)),
              ],
            ),
            SizedBox(height: Tokens.space[2]),
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: QuizLook.termsMax),
              child: SingleChildScrollView(
                child: Text(terms, key: const Key('quiz-terms-text'), style: _t(context, Tokens.preview)),
              ),
            ),
            SizedBox(height: Tokens.space[3]),
            Container(height: 0.5, color: paletteOf(context).separator),
            CupertinoButton(
              key: const Key('quiz-agree'),
              padding: EdgeInsets.only(top: Tokens.space[2]),
              minimumSize: const Size(44, 44),
              onPressed: () => onAgree(!agreed),
              child: Row(
                children: [
                  AnimatedContainer(
                    duration: const Duration(milliseconds: 180),
                    width: QuizLook.check,
                    height: QuizLook.check,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      color: agreed ? paletteOf(context).accent : const Color(0x00000000),
                      border: Border.all(color: agreed ? paletteOf(context).accent : paletteOf(context).tertiaryLabel, width: 1.5),
                    ),
                    child: agreed ? const Icon(Ic.check, size: 16, color: _white) : null,
                  ),
                  SizedBox(width: Tokens.space[2]),
                  Expanded(child: Text(l.jqTermsAgree, style: _t(context, Tokens.body))),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// One question: number, words, and the choices (or a field to write in).
class _QuestionCard extends StatelessWidget {
  const _QuestionCard({
    super.key,
    required this.place,
    required this.total,
    required this.q,
    required this.picked,
    required this.right,
    required this.shakes,
    required this.rest,
    required this.written,
    required this.onPick,
    required this.onWrite,
  });
  final int place, total;
  final GateQuestion q;
  final int? picked;
  final bool? right;
  final int shakes;
  final Duration rest;
  final TextEditingController written;
  final ValueChanged<int> onPick;
  final VoidCallback onWrite;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final resting = rest > Duration.zero;
    final mm = rest.inSeconds ~/ 60, ss = (rest.inSeconds % 60).toString().padLeft(2, '0');
    final note = resting
        ? l.jqRest('$mm:$ss')
        : switch (right) {
            false => l.gateTryAgain,
            true => l.jqRight,
            _ => '',
          };
    final p = paletteOf(context);
    final noteColor = resting ? p.secondaryLabel : (right == true ? p.accent : QuizLook.wrong);
    return _Shake(
      shakes: shakes,
      child: _Card(
        child: Padding(
          padding: EdgeInsets.all(QuizLook.pad),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                l.gateStep(place, total),
                key: const Key('quiz-step'),
                style: _t(context, Tokens.caption, alpha: 0.85, weight: Tokens.semi),
              ),
              SizedBox(height: Tokens.space[1]),
              Text(
                q.q,
                key: const Key('quiz-question'),
                style: _t(context, Tokens.cardTitle, weight: Tokens.semi),
              ),
              SizedBox(height: Tokens.space[3]),
              if (q.quiz)
                AnimatedOpacity(
                  duration: const Duration(milliseconds: 200),
                  opacity: resting ? 0.5 : 1,
                  child: Column(
                    children: [
                      for (var i = 0; i < q.choices.length; i++) ...[
                        if (i > 0) SizedBox(height: Tokens.space[1]),
                        _Choice(
                          key: Key('quiz-choice-$i'),
                          n: i + 1,
                          text: q.choices[i],
                          state: picked != i ? '' : (right == null ? 'checking' : (right! ? 'right' : 'wrong')),
                          onTap: resting ? null : () => onPick(i),
                        ),
                      ],
                    ],
                  ),
                )
              else
                ClipRRect(
                  borderRadius: BorderRadius.circular(QuizLook.choiceRadius),
                  child: ColoredBox(
                    color: _fill(context),
                    child: CupertinoTextField.borderless(
                      key: const Key('quiz-written'),
                      controller: written,
                      autofocus: true,
                      minLines: 3,
                      maxLines: 6,
                      maxLength: 300,
                      placeholder: l.gateAnswerHint,
                      style: _t(context, Tokens.body),
                      placeholderStyle: Tokens.body.style.copyWith(color: paletteOf(context).tertiaryLabel),
                      padding: EdgeInsets.all(Tokens.space[3]),
                      onChanged: (_) => onWrite(),
                    ),
                  ),
                ),
              AnimatedSize(
                duration: const Duration(milliseconds: 200),
                child: note.isEmpty
                    ? const SizedBox(width: double.infinity)
                    : Padding(
                        padding: EdgeInsets.only(top: Tokens.space[2]),
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            Icon(resting ? Ic.clock : (right == true ? Ic.picked : Ic.warningCircle), size: 18, color: noteColor),
                            SizedBox(width: Tokens.space[1]),
                            Flexible(
                              child: Text(
                                note,
                                key: Key(resting ? 'quiz-rest' : (right == true ? 'quiz-right' : 'quiz-try-again')),
                                style: Tokens.preview.style.copyWith(color: noteColor, fontWeight: Tokens.semi),
                              ),
                            ),
                          ],
                        ),
                      ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A quiz choice: a lighter glass row with its number; right = white with
/// a check in our colour, wrong = soft red with a cross.
class _Choice extends StatelessWidget {
  const _Choice({super.key, required this.n, required this.text, required this.state, required this.onTap});
  final int n;
  final String text;

  /// '', 'checking', 'right', 'wrong'.
  final String state;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    final right = state == 'right', wrong = state == 'wrong';
    final fill = right ? p.accent : (wrong ? QuizLook.wrong : _fill(context));
    final text = right || wrong ? _white : p.label;
    return Semantics(
      button: true,
      selected: right,
      child: GestureDetector(
        onTap: onTap,
        behavior: HitTestBehavior.opaque,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 200),
          curve: Curves.easeOut,
          constraints: const BoxConstraints(minHeight: QuizLook.choice),
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[2], vertical: Tokens.space[1] + 2),
          decoration: BoxDecoration(
            color: fill,
            borderRadius: BorderRadius.circular(QuizLook.choiceRadius),
            border: Border.all(color: state == 'checking' ? p.accent : const Color(0x00000000), width: 1.5),
          ),
          child: Row(
            children: [
              AnimatedContainer(
                duration: const Duration(milliseconds: 200),
                width: QuizLook.badge,
                height: QuizLook.badge,
                alignment: Alignment.center,
                decoration: BoxDecoration(shape: BoxShape.circle, color: right || wrong ? _white.withValues(alpha: 0.25) : _cardColor(context)),
                child: switch (state) {
                  'right' => const Icon(Ic.check, size: 16, color: _white),
                  'wrong' => const Icon(Ic.close, size: 15, color: _white),
                  _ => Text(
                    '$n',
                    style: Tokens.caption.style.copyWith(color: p.secondaryLabel, fontWeight: Tokens.semi),
                  ),
                },
              ),
              SizedBox(width: Tokens.space[2]),
              Expanded(
                child: Text(
                  this.text,
                  style: Tokens.body.style.copyWith(color: text, fontWeight: right ? Tokens.semi : null),
                ),
              ),
              if (state == 'checking') const CupertinoActivityIndicator(),
            ],
          ),
        ),
      ),
    );
  }
}

/// Shakes its child sideways once each time [shakes] goes up.
class _Shake extends StatefulWidget {
  const _Shake({required this.shakes, required this.child});
  final int shakes;
  final Widget child;

  @override
  State<_Shake> createState() => _ShakeState();
}

class _ShakeState extends State<_Shake> with SingleTickerProviderStateMixin {
  late final c = AnimationController(vsync: this, duration: const Duration(milliseconds: 420));

  @override
  void didUpdateWidget(_Shake old) {
    super.didUpdateWidget(old);
    if (widget.shakes > old.shakes && !MediaQuery.disableAnimationsOf(context)) c.forward(from: 0);
  }

  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: c,
    builder: (_, child) => Transform.translate(offset: Offset(math.sin(c.value * math.pi * 5) * 9 * (1 - c.value), 0), child: child),
    child: widget.child,
  );
}

/// The end: in (party + dust), waiting, turned down or failed.
class _Result extends StatelessWidget {
  const _Result({super.key, required this.result, required this.name, required this.channel, required this.preview});
  final String result, name;
  final bool channel, preview;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final (emoji, title, line) = switch (result) {
      'sending' => ('', l.jqChecking, ''),
      'in' => ('🥳', l.gateYoureIn, preview ? l.jqPreviewDone : (channel ? l.jqInBodyChannel : l.jqInBody)),
      'no' => ('🙅', l.gateNotIn, l.gateNotInBody),
      'failed' => ('⚠️', l.gateFailed, ''),
      _ => ('💌', l.gateWaiting, AppScope.read(context).backend.gateOnPhones ? l.jqWaitingBody : l.gateWaitingBody),
    };
    return Padding(
      padding: EdgeInsets.only(top: QuizLook.resultTop),
      child: Column(
        children: [
          SizedBox.square(
            dimension: QuizLook.resultArt,
            child: Stack(
              alignment: Alignment.center,
              children: [
                if (result == 'in' || result == 'sending') Positioned.fill(child: _Dust(burst: result == 'in')),
                if (emoji.isEmpty)
                  const CupertinoActivityIndicator(radius: 16)
                else
                  TweenAnimationBuilder<double>(
                    tween: Tween(begin: 0.4, end: 1),
                    duration: Duration(milliseconds: MediaQuery.disableAnimationsOf(context) ? 0 : 520),
                    curve: Curves.elasticOut,
                    builder: (_, v, child) => Transform.scale(scale: v, child: child),
                    child: BigEmojiArt(emoji, size: QuizLook.resultEmoji),
                  ),
              ],
            ),
          ),
          SizedBox(height: Tokens.space[2]),
          Text(title, key: const Key('quiz-result-title'), textAlign: TextAlign.center, style: _t(context, Tokens.screenTitle)),
          if (line.isNotEmpty) ...[
            SizedBox(height: Tokens.space[1]),
            Padding(
              padding: EdgeInsets.symmetric(horizontal: Tokens.space[3]),
              child: Text(line, textAlign: TextAlign.center, style: _t(context, Tokens.body, alpha: 0.9)),
            ),
          ],
          if (result == 'in' && !preview) ...[
            SizedBox(height: Tokens.space[4]),
            DecoratedBox(
              decoration: BoxDecoration(color: _cardColor(context), borderRadius: BorderRadius.circular(Tokens.capsule)),
              child: Padding(
                padding: EdgeInsets.fromLTRB(Tokens.space[1], Tokens.space[1], Tokens.space[3], Tokens.space[1]),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Avatar(name: name, size: QuizLook.chipAvatar, squircle: true),
                    SizedBox(width: Tokens.space[2]),
                    Flexible(
                      child: Text(
                        name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: _t(context, Tokens.preview, weight: Tokens.semi),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

/// Burumy's scattering dust in white: bursts out once when in, drifts
/// slowly while checking. Still (one frame) with reduce motion.
class _Dust extends StatefulWidget {
  const _Dust({required this.burst});
  final bool burst;

  @override
  State<_Dust> createState() => _DustState();
}

class _DustState extends State<_Dust> with SingleTickerProviderStateMixin {
  late final c = AnimationController(
    vsync: this,
    duration: Duration(milliseconds: widget.burst ? 1400 : 2600),
  );

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (MediaQuery.disableAnimationsOf(context)) {
        c.value = 0.5;
      } else if (widget.burst) {
        c.forward();
      } else {
        c.repeat();
      }
    });
  }

  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => IgnorePointer(
    child: AnimatedBuilder(
      animation: c,
      builder: (_, _) => CustomPaint(painter: _DustPainter(c.value, widget.burst, paletteOf(context).accent)),
    ),
  );
}

class _DustPainter extends CustomPainter {
  _DustPainter(this.t, this.burst, this.color);
  final double t;
  final bool burst;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final r = math.Random(7);
    for (var i = 0; i < 34; i++) {
      final a = r.nextDouble() * math.pi * 2;
      final speed = .55 + r.nextDouble() * .45;
      final dot = 1.4 + r.nextDouble() * 2.8;
      final double k, alpha;
      if (burst) {
        k = Curves.easeOutCubic.transform(t) * speed;
        alpha = (1 - t) * .9;
      } else {
        k = (t * speed + r.nextDouble()) % 1.0;
        alpha = .55 * (1 - k);
      }
      final d = size.width * (.22 + .34 * k);
      canvas.drawCircle(c + Offset(math.cos(a), math.sin(a)) * d, dot * (1 - k * .4), Paint()..color = color.withValues(alpha: alpha.clamp(0, 1)));
    }
  }

  @override
  bool shouldRepaint(_DustPainter old) => old.t != t || old.burst != burst || old.color != color;
}

/// Sizes of the join quiz (pt).
class QuizLook {
  const QuizLook._();
  static const avatar = 56.0, chipAvatar = 28.0, side = 44.0, bar = 4.0, button = 52.0, cardRadius = 22.0;
  static const pad = 20.0, choice = 52.0, choiceRadius = 16.0, badge = 28.0, check = 24.0;
  static const titleEmoji = 28.0, termsMax = 240.0;
  static const resultTop = 0.0, resultArt = 200.0, resultEmoji = 112.0;

  /// The join sheet: corner, and the least room left above it.
  static const sheetRadius = 30.0, sheetGap = 24.0;

  /// Wrong pick fill (iOS system red, under glass).
  static const wrong = Color(0xFFFF453A);
}
