// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 가입 심사 도우미 (join helper) screens (Features.joinGate).
// - GatePage: admins switch the helper on, write join questions (written
//   or quiz), set the rules, see the log. iOS Settings layout.
// - GateQuestionPage: one question; quiz = 2-6 choices, tap one as right.
// - GateLogPage: who the helper let in, turned down or left for admins.
// - JoinQuizPage: the person asking answers the questions; quiz answers are
//   checked at once (right / try again), then the request goes out and
//   the helper answers within seconds.
// The helper has no encryption keys: it can't read the chat (shown on the
// page with the live key count).
import 'dart:async';

import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../core/features.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'common.dart';
import 'glass.dart';
import 'ios.dart';
import 'ios_route.dart';
import 'settings_kit.dart';
import '../design/icons.dart';
import 'join_quiz_page.dart';

export 'join_quiz_page.dart' show JoinQuizPage, JoinSheet, showJoinSheet;

class GatePage extends StatefulWidget {
  const GatePage({super.key, required this.roomId, this.name = ''});
  final String roomId;

  /// The room's name (the preview's title).
  final String name;

  @override
  State<GatePage> createState() => _GatePageState();
}

class _GatePageState extends State<GatePage> {
  GateSettings gate = const GateSettings();
  List<GateQuestion> questions = const [];
  GateHelper helper = const GateHelper();
  int logCount = 0;
  bool loaded = false;
  bool busy = false;

  Backend get b => AppScope.read(context).backend;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => load());
  }

  Future<void> load() async {
    final cfg = await b.roomConfig(widget.roomId);
    final h = await b.gateHelper(widget.roomId).catchError((_) => const GateHelper());
    final log = await b.gateLog(widget.roomId).catchError((_) => const <GateEntry>[]);
    if (!mounted) return;
    setState(() {
      gate = GateSettings.from(cfg);
      questions = GateQuestion.listFrom(cfg);
      helper = h;
      logCount = log.length;
      loaded = true;
    });
  }

  Future<void> saveGate(GateSettings g) async {
    final before = gate;
    setState(() => gate = g);
    try {
      await b.setRoomConfig(widget.roomId, 'gate', g.toJson());
    } catch (_) {
      if (mounted) setState(() => gate = before);
    }
  }

  Future<void> saveQuestions(List<GateQuestion> qs) async {
    final before = questions;
    setState(() => questions = qs);
    try {
      await b.setRoomConfig(widget.roomId, 'join_questions', qs.isEmpty ? null : [for (final q in qs) q.toJson()]);
    } catch (_) {
      if (mounted) setState(() => questions = before);
    }
  }

  Future<void> setOn(bool on) async {
    setState(() => busy = true);
    try {
      // The helper reads the switch when it comes in, so write it first.
      if (on) await saveGate(gate.copyWith(on: true));
      await b.setGateHelper(widget.roomId, on);
      if (!on) await saveGate(gate.copyWith(on: false));
    } catch (_) {}
    await load();
    if (mounted) setState(() => busy = false);
  }

  Future<void> editQuestion(int? i) async {
    final r = await Navigator.of(context).push<Object>(IosPageRoute(builder: (_) => GateQuestionPage(initial: i == null ? null : questions[i])));
    if (r == null) return;
    final next = List.of(questions);
    if (r == GateQuestionPage.removed) {
      if (i != null) next.removeAt(i);
    } else if (r is GateQuestion) {
      i == null ? next.add(r) : next[i] = r;
    }
    await saveQuestions(next);
  }

  Future<void> editTerms() async {
    final r = await Navigator.of(context).push<String>(IosPageRoute(builder: (_) => GateTermsPage(initial: gate.terms)));
    if (r != null) await saveGate(gate.copyWith(terms: r));
  }

  Future<void> editWords() async {
    final r = await Navigator.of(context).push<List<String>>(IosPageRoute(builder: (_) => GateWordsPage(initial: gate.words)));
    if (r != null) await saveGate(gate.copyWith(words: r));
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    String kindOf(GateQuestion q) => q.quiz ? l.gateQuizKind(q.choices.length) : l.gateWrittenKind;
    // New engine: the admins' phones run the rules, no helper account.
    final phones = b.gateOnPhones;
    return SettingsScaffold(
      title: l.gateTitle,
      children: [
        HeaderCard(color: p.tileGreen, icon: Ic.personCheck, title: l.gateTitle, body: phones ? l.gateHeaderPhones : l.gateHeader),
        if (!loaded)
          Padding(
            padding: EdgeInsets.only(top: Tokens.space[5]),
            child: const Center(child: CupertinoActivityIndicator()),
          )
        else ...[
          group(context, footer: phones ? l.gateOnInfoPhones : l.gateOnInfo, [
            IosTile(
              title: Text(l.gateOn),
              trailing: busy
                  ? const CupertinoActivityIndicator()
                  : IosSwitch(key: const Key('gate-on'), value: gate.on, activeTrackColor: p.accent, onChanged: setOn),
            ),
          ]),
          if (gate.on && !phones)
            group(context, header: l.gateSafety, footer: l.gateSafetyInfo, [
              IosTile(
                key: const Key('gate-keys'),
                leading: iconTile(helper.devices == 0 ? p.tileGreen : Palette.tileRed, Ic.security),
                title: Text(helper.devices == 0 ? l.gateCantRead : l.gateHasKeys),
                additionalInfo: Text(l.gateKeyCount(helper.devices)),
              ),
            ]),
          group(context, header: l.gateTermsTitle, footer: l.gateTermsInfo, [
            NavRow(
              key: const Key('gate-terms'),
              title: l.gateTerms,
              value: gate.terms.trim().isEmpty ? l.gateTermsNone : l.gateTermsOn,
              onTap: editTerms,
            ),
          ]),
          group(context, header: l.gateQuestions, footer: phones ? l.gateQuestionsInfoPhones : l.gateQuestionsInfo, [
            for (var i = 0; i < questions.length; i++)
              IosTile(
                key: Key('gate-q-$i'),
                title: Text(questions[i].q, maxLines: 2, overflow: TextOverflow.ellipsis),
                subtitle: Text(kindOf(questions[i])),
                trailing: const IosChevron(),
                onTap: () => editQuestion(i),
              ),
            if (questions.length < GateQuestion.max)
              IosTile(
                key: const Key('gate-q-add'),
                leading: Icon(Ic.plusCircle, color: p.accent, size: 22),
                title: Text(l.gateAddQuestion, style: TextStyle(color: p.accent)),
                onTap: () => editQuestion(null),
              ),
          ]),
          group(context, header: l.gateRules, footer: l.gateRulesInfo, [
            IosTile(
              title: Text(l.gateNeedAnswers),
              trailing: IosSwitch(
                key: const Key('gate-need'),
                value: gate.needAnswers,
                activeTrackColor: p.accent,
                onChanged: (v) => saveGate(gate.copyWith(needAnswers: v)),
              ),
            ),
            NavRow(key: const Key('gate-words'), title: l.gateWords, value: '${gate.words.length}', onTap: editWords),
          ]),
          // AI check of written answers: only when cloud AI exists at all
          // (Features.cloudAi, off) and the room's owner turns it on.
          if (Features.cloudAi)
            group(context, footer: l.gateAiInfo, [
              IosTile(
                title: Text(l.gateAi),
                trailing: IosSwitch(
                  value: gate.ai,
                  activeTrackColor: p.accent,
                  onChanged: (v) => saveGate(gate.copyWith(ai: v)),
                ),
              ),
            ]),
          if (questions.isNotEmpty || gate.terms.trim().isNotEmpty)
            group(context, footer: l.jqPreviewInfo, [
              NavRow(
                key: const Key('gate-preview'),
                color: p.tileGreen,
                icon: Ic.eye,
                title: l.jqPreviewRow,
                onTap: () => showJoinSheet<void>(
                  context,
                  JoinQuizPage(kind: 'preview', code: widget.roomId, name: widget.name, questions: questions, terms: gate.terms, preview: true, sheet: true),
                ),
              ),
            ]),
          group(context, [
            NavRow(
              key: const Key('gate-log'),
              color: Palette.tileIndigo,
              icon: Ic.list,
              title: l.gateLog,
              value: '$logCount',
              onTap: () async {
                await Navigator.of(context).push(IosPageRoute(builder: (_) => GateLogPage(roomId: widget.roomId)));
                await load();
              },
            ),
          ]),
        ],
      ],
    );
  }
}

/// One join question. Pops a GateQuestion, [removed], or null (back).
class GateQuestionPage extends StatefulWidget {
  const GateQuestionPage({super.key, this.initial});
  final GateQuestion? initial;

  static const removed = 'removed';

  @override
  State<GateQuestionPage> createState() => _GateQuestionPageState();
}

class _GateQuestionPageState extends State<GateQuestionPage> {
  late final q = TextEditingController(text: widget.initial?.q ?? '');
  late bool quiz = widget.initial?.quiz ?? true;
  late final choices = [
    for (final c in (widget.initial?.quiz == true ? widget.initial!.choices : const ['', ''])) TextEditingController(text: c),
  ];
  late int right = widget.initial?.quiz == true ? widget.initial!.right : 0;

  @override
  void dispose() {
    q.dispose();
    for (final c in choices) {
      c.dispose();
    }
    super.dispose();
  }

  bool get ok =>
      q.text.trim().isNotEmpty &&
      (!quiz || (choices.length >= GateQuestion.choicesMin && choices.every((c) => c.text.trim().isNotEmpty) && right < choices.length));

  void done() =>
      Navigator.of(context).pop(GateQuestion(q: q.text.trim(), choices: quiz ? [for (final c in choices) c.text.trim()] : const [], right: quiz ? right : -1));

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    Widget field(Key key, TextEditingController c, String hint, int max) => CupertinoTextField.borderless(
      key: key,
      controller: c,
      placeholder: hint,
      maxLength: max,
      style: Tokens.body.style.copyWith(color: p.label),
      padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[2] + 2),
      onChanged: (_) => setState(() {}),
    );
    return SettingsScaffold(
      title: widget.initial == null ? l.gateAddQuestion : l.gateEditQuestion,
      trailing: [GlassDone(key: const Key('gate-q-done'), onTap: ok ? done : null)],
      children: [
        group(context, [field(const Key('gate-q-text'), q, l.gateQuestionHint, GateQuestion.qMax)]),
        Padding(
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[1]),
          child: CupertinoSlidingSegmentedControl<bool>(
            key: const Key('gate-q-kind'),
            groupValue: quiz,
            children: {true: Text(l.gateQuizShort), false: Text(l.gateWrittenKind)},
            onValueChanged: (v) => setState(() => quiz = v ?? quiz),
          ),
        ),
        if (quiz)
          group(context, header: l.gateChoices, footer: l.gateChoicesInfo, [
            for (var i = 0; i < choices.length; i++)
              Row(
                children: [
                  CupertinoButton(
                    key: Key('gate-right-$i'),
                    padding: EdgeInsets.only(left: Tokens.space[3]),
                    minimumSize: const Size(44, 44),
                    onPressed: () => setState(() => right = i),
                    child: Icon(right == i ? Ic.picked : Ic.circle, color: right == i ? p.accent : p.chevron, size: 24),
                  ),
                  Expanded(child: field(Key('gate-choice-$i'), choices[i], l.gateChoiceHint(i + 1), GateQuestion.choiceMax)),
                  if (choices.length > GateQuestion.choicesMin)
                    CupertinoButton(
                      key: Key('gate-choice-del-$i'),
                      padding: EdgeInsets.only(right: Tokens.space[3]),
                      minimumSize: const Size(44, 44),
                      onPressed: () => setState(() {
                        choices.removeAt(i).dispose();
                        if (right >= choices.length) right = choices.length - 1;
                        if (right > i) right--;
                      }),
                      child: const Icon(Ic.remove, color: Palette.tileRed, size: 22),
                    ),
                ],
              ),
            if (choices.length < GateQuestion.choicesMax)
              IosTile(
                key: const Key('gate-choice-add'),
                leading: Icon(Ic.plusCircle, color: p.accent, size: 22),
                title: Text(l.gateAddChoice, style: TextStyle(color: p.accent)),
                onTap: () => setState(() => choices.add(TextEditingController())),
              ),
          ])
        else
          Padding(
            padding: EdgeInsets.symmetric(horizontal: Tokens.space[4], vertical: Tokens.space[1]),
            child: Text(l.gateWrittenInfo, style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
          ),
        if (widget.initial != null)
          group(context, [
            IosTile(
              key: const Key('gate-q-remove'),
              title: Text(l.gateRemoveQuestion, style: const TextStyle(color: Palette.tileRed)),
              onTap: () => Navigator.of(context).pop(GateQuestionPage.removed),
            ),
          ]),
      ],
    );
  }
}

/// Words that get a request turned down, one per line.
class GateWordsPage extends StatefulWidget {
  const GateWordsPage({super.key, required this.initial});
  final List<String> initial;

  @override
  State<GateWordsPage> createState() => _GateWordsPageState();
}

class _GateWordsPageState extends State<GateWordsPage> {
  late final c = TextEditingController(text: widget.initial.join('\n'));

  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    return SettingsScaffold(
      title: l.gateWords,
      trailing: [
        GlassDone(
          key: const Key('gate-words-done'),
          onTap: () => Navigator.of(context).pop([
            for (final w in c.text.split(RegExp(r'[\n,]')).map((w) => w.trim()).where((w) => w.isNotEmpty).toSet().take(GateSettings.wordsMax))
              w.length > 32 ? w.substring(0, 32) : w,
          ]),
        ),
      ],
      children: [
        group(context, footer: l.gateWordsInfo, [
          CupertinoTextField.borderless(
            key: const Key('gate-words-field'),
            controller: c,
            autofocus: true,
            minLines: 4,
            maxLines: 10,
            placeholder: l.gateWordsHint,
            style: Tokens.body.style.copyWith(color: p.label),
            padding: EdgeInsets.all(Tokens.space[3]),
          ),
        ]),
      ],
    );
  }
}

/// The rules people agree to before the questions ('' = none).
class GateTermsPage extends StatefulWidget {
  const GateTermsPage({super.key, required this.initial});
  final String initial;

  @override
  State<GateTermsPage> createState() => _GateTermsPageState();
}

class _GateTermsPageState extends State<GateTermsPage> {
  late final c = TextEditingController(text: widget.initial);

  @override
  void dispose() {
    c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    return SettingsScaffold(
      title: l.gateTerms,
      trailing: [GlassDone(key: const Key('gate-terms-done'), onTap: () => Navigator.of(context).pop(c.text.trim()))],
      children: [
        group(context, footer: l.gateTermsEditInfo, [
          CupertinoTextField.borderless(
            key: const Key('gate-terms-field'),
            controller: c,
            autofocus: true,
            minLines: 6,
            maxLines: 14,
            maxLength: GateSettings.termsMax,
            placeholder: l.gateTermsHint,
            style: Tokens.body.style.copyWith(color: p.label),
            padding: EdgeInsets.all(Tokens.space[3]),
          ),
        ]),
      ],
    );
  }
}

class GateLogPage extends StatefulWidget {
  const GateLogPage({super.key, required this.roomId});
  final String roomId;

  @override
  State<GateLogPage> createState() => _GateLogPageState();
}

class _GateLogPageState extends State<GateLogPage> {
  List<GateEntry>? list;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      final r = await AppScope.read(context).backend.gateLog(widget.roomId);
      if (mounted) setState(() => list = r);
    });
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    String why(String v) => switch (v) {
      'ok' => l.gateWhyOk,
      'ai' => l.gateWhyAi,
      'quiz' => l.gateWhyQuiz,
      'empty' => l.gateWhyEmpty,
      'words' => l.gateWhyWords,
      'fake' => l.gateWhyFake,
      'checking' => l.gateWhyChecking,
      _ => l.gateWhyHeld,
    };
    final now = list;
    return SettingsScaffold(
      title: l.gateLog,
      children: [
        if (now == null)
          Padding(
            padding: EdgeInsets.only(top: Tokens.space[5]),
            child: const Center(child: CupertinoActivityIndicator()),
          )
        else if (now.isEmpty)
          Padding(
            padding: EdgeInsets.all(Tokens.space[5]),
            child: Text(
              l.gateLogNone,
              key: const Key('gate-log-empty'),
              textAlign: TextAlign.center,
              style: Tokens.body.style.copyWith(color: p.secondaryLabel),
            ),
          )
        else
          group(context, footer: l.gateLogInfo, [
            for (final e in now)
              IosTile(
                key: Key('gate-log-${e.userId}'),
                leadingSize: Tokens.memberAvatar,
                padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[1]),
                leading: Avatar(name: e.name, size: Tokens.memberAvatar, userId: e.userId),
                title: Text(e.name),
                subtitle: Text('${why(e.verdict)} · ${shortTime(context, e.at)}', style: Tokens.preview.style.copyWith(color: p.secondaryLabel)),
                additionalInfo: Text(
                  switch (e.kind) {
                    'in' => l.gateIn,
                    'out' => l.gateOut,
                    _ => l.gateHeld,
                  },
                  style: TextStyle(
                    color: switch (e.kind) {
                      'in' => p.accent,
                      'out' => Palette.tileRed,
                      _ => Palette.tileOrange,
                    },
                  ),
                ),
              ),
          ]),
      ],
    );
  }
}
