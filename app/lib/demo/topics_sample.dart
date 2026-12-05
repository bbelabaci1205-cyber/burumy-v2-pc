// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Look-only demo for 주제 (group topics, tip 527): a club group with topics
// switched on (side rail), some unread in 천문 and 맛집, 화학 closed.
// I'm the owner, so 운영 도구 > 주제 can switch tabs/list and add topics.
import 'dart:convert';

import '../core/backend.dart';
import '../core/topics.dart';
import 'demo_backend.dart';

/// [at]: the time the sample is built around (tests pin it).
void addTopicsSample(FakeBackend b, bool ko, {DateTime? at}) {
  const id = '!science';
  final now = at ?? DateTime.now();
  b.names[id] = ko ? '과학 동아리' : 'Science Club';
  b.groups.add(id);
  b.roomMembers[id] = [
    const Member(userId: '@me:test', name: 'me', role: 'owner'),
    Member(userId: '@mina:test', name: ko ? '미나' : 'Mina', role: 'admin'),
    Member(userId: '@leo:test', name: ko ? '레오' : 'Leo', role: 'member'),
    Member(userId: '@jun:test', name: ko ? '준' : 'Jun', role: 'member'),
    Member(userId: '@sora:test', name: ko ? '소라' : 'Sora', role: 'member'),
  ];
  final t = Topics(
    on: true,
    list: [
      const Topic(id: Topics.general),
      Topic(id: 'tnews', name: ko ? '공지' : 'News', icon: 'p:news'),
      Topic(id: 'tastro', name: ko ? '천문' : 'Astronomy', color: 2),
      Topic(id: 'tchem', name: ko ? '화학' : 'Chemistry', color: 3, closed: true),
      Topic(id: 'tfood', name: ko ? '맛집' : 'Food', icon: 'p:food', color: 6),
    ],
    salt: '5c1e7a0b2d9f4e63a8b1c0d2e3f40516',
  );
  final pack = t.toJson();
  b.prefs['topics:$id'] = jsonEncode(pack);
  b.roomConfigs[id] = {
    ...?b.roomConfigs[id],
    Topics.cfgKey: {'h': Topics.fingerprint(pack)},
  };
  var n = 0;
  Msg m(String who, String text, int minAgo, [String? topic]) => Msg(
    id: 'sci${n++}',
    sender: who,
    body: text,
    time: now.subtract(Duration(minutes: minAgo)),
    mine: who == '@me:test',
    kind: 'text',
    topic: topic,
  );
  b.rooms[id] = [
    m('@sora:test', ko ? '안녕하세요! 이번에 새로 들어왔어요 🙌' : 'Hi! I just joined 🙌', 300),
    m('@mina:test', ko ? '이번 주 토요일 오후 2시, 과학관 앞에서 모여요.' : 'Saturday 2 PM, in front of the science museum.', 240, 'tnews'),
    m('@mina:test', ko ? '준비물: 쌍안경, 공책, 따뜻한 옷' : 'Bring binoculars, a notebook and warm clothes.', 238, 'tnews'),
    m('@me:test', ko ? '확인했어요!' : 'Got it!', 200, 'tnews'),
    m('@jun:test', ko ? '소금물 전기분해 결과 정리해서 올렸어요.' : 'I posted the salt-water electrolysis notes.', 180, 'tchem'),
    m('@mina:test', ko ? '화학 주제는 실험이 끝나서 닫아 둘게요.' : 'Closing Chemistry now that the experiment is done.', 170, 'tchem'),
    m('@leo:test', ko ? '어제 개기월식 보신 분? 달이 정말 빨갰어요 🌕' : 'Anyone see the lunar eclipse last night? So red 🌕', 50, 'tastro'),
    m('@sora:test', ko ? '저 봤어요! 사진도 찍었는데 흔들렸어요 😅' : 'Me! My photo came out blurry 😅', 45, 'tastro'),
    m('@leo:test', ko ? '다음엔 삼각대 가져가요. 토성 고리도 보일 거예요.' : 'Bring a tripod next time. Saturn\'s rings should show too.', 40, 'tastro'),
    m('@jun:test', ko ? '모임 끝나고 근처 국밥집 어때요?' : 'Soup place nearby after the meetup?', 20, 'tfood'),
    m('@sora:test', ko ? '좋아요! 과학관 옆 골목에 맛집 있어요.' : 'Yes! There\'s a good one in the alley next to the museum.', 12, 'tfood'),
    m('@leo:test', ko ? '다들 토요일에 봬요!' : 'See you all Saturday!', 5),
  ];
  // Read up to 3 hours ago in 천문/맛집 (unread counts), the rest seen.
  final seen = now.millisecondsSinceEpoch;
  b.prefs['topic_seen:$id'] = jsonEncode({
    'g': seen,
    'tnews': seen,
    'tchem': seen,
    'tastro': now.subtract(const Duration(hours: 3)).millisecondsSinceEpoch,
    'tfood': now.subtract(const Duration(hours: 3)).millisecondsSinceEpoch,
  });
  b.unreadCounts[id] = 5;
}

/// Two more groups with 주제 (Eric 2026-12-03: "주제 탭이 안 보여"), so every
/// way it looks is in the preview: 제주 여행 모임 opens with the tabs on TOP
/// (I'm an admin, so I can add topics there too), 코딩 스터디 shows its
/// topics as a LIST first and I'm a plain member (what most people see).
/// [at]: the time the sample is built around (tests pin it).
void addMoreTopicsSample(FakeBackend b, bool ko, {DateTime? at}) {
  final now = at ?? DateTime.now();
  String k(String a, String e) => ko ? a : e;
  var n = 0;
  void group(
    String id,
    String name,
    List<Member> members,
    Topics t,
    List<(String, String, int, String?)> lines, {
    Map<String, int> unreadFrom = const {},
  }) {
    b.names[id] = name;
    b.groups.add(id);
    b.roomMembers[id] = members;
    final pack = t.toJson();
    b.prefs['topics:$id'] = jsonEncode(pack);
    b.roomConfigs[id] = {
      ...?b.roomConfigs[id],
      Topics.cfgKey: {'h': Topics.fingerprint(pack)},
    };
    b.rooms[id] = [
      for (final (who, text, minAgo, topic) in lines)
        Msg(
          id: 'tp${n++}',
          sender: who,
          body: text,
          time: now.subtract(Duration(minutes: minAgo)),
          mine: who == '@me:test',
          kind: 'text',
          topic: topic,
        ),
    ];
    final seen = now.millisecondsSinceEpoch;
    b.prefs['topic_seen:$id'] = jsonEncode({
      for (final x in t.list) x.id: unreadFrom.containsKey(x.id) ? now.subtract(Duration(minutes: unreadFrom[x.id]!)).millisecondsSinceEpoch : seen,
    });
    b.unreadCounts[id] = lines.where((l) => l.$1 != '@me:test' && unreadFrom.containsKey(l.$4 ?? Topics.general) && l.$3 < unreadFrom[l.$4 ?? Topics.general]!).length;
  }

  // 1. Tabs on top (this phone remembers the place: "탭 위치 바꾸기").
  const trip = '!trip-topics';
  group(
    trip,
    k('제주 여행 모임', 'Jeju trip'),
    [
      Member(userId: '@yuna:test', name: k('유나', 'Yuna'), role: 'owner'),
      const Member(userId: '@me:test', name: 'me', role: 'admin'),
      Member(userId: '@dohyun:test', name: k('도현', 'Dohyun'), role: 'admin'),
      Member(userId: '@seri:test', name: k('세리', 'Seri'), role: 'member'),
    ],
    Topics(
      on: true,
      list: [
        const Topic(id: Topics.general),
        Topic(id: 'tplan', name: k('일정', 'Plan'), icon: 'p:cal'),
        Topic(id: 'tstay', name: k('숙소', 'Stay'), icon: 'p:home', color: 3),
        Topic(id: 'tfood', name: k('맛집', 'Food'), icon: 'p:food', color: 6),
        Topic(id: 'tpay', name: k('정산', 'Costs'), color: 4),
      ],
      salt: '8a2f61c0d94b7e35a1c6f0e2b8d3a947',
    ),
    [
      ('@yuna:test', k('다음 달 둘째 주에 제주 가요! 주제별로 나눠서 얘기해요 ✈️', 'Jeju in the second week of next month! Let\'s talk by topic ✈️'), 600, null),
      ('@yuna:test', k('금요일 아침 9시 김포 출발, 일요일 저녁 7시 도착이에요.', 'Fly out Friday 9 am from Gimpo, back Sunday 7 pm.'), 420, 'tplan'),
      ('@dohyun:test', k('첫날 오후엔 성산일출봉, 둘째 날은 우도 어때요?', 'Seongsan on day one, Udo island on day two?'), 400, 'tplan'),
      ('@me:test', k('좋아요! 우도는 자전거 빌려서 돌아요 🚲', 'Yes! Let\'s rent bikes on Udo 🚲'), 390, 'tplan'),
      ('@seri:test', k('함덕 근처 독채 찾았어요. 4명이 1박 18만 원이에요.', 'Found a house near Hamdeok, 180k a night for 4.'), 300, 'tstay'),
      ('@yuna:test', k('사진 보니까 마당도 있네요. 여기로 해요!', 'It has a garden too. Let\'s book it!'), 290, 'tstay'),
      ('@dohyun:test', k('흑돼지 골목은 저녁에 줄이 길대요. 5시 전에 가요.', 'The black pork street has long lines at night. Go before 5.'), 60, 'tfood'),
      ('@seri:test', k('귤 따기 체험도 넣어요 🍊 아이들도 좋아해요', 'Let\'s add tangerine picking 🍊'), 40, 'tfood'),
      ('@yuna:test', k('숙소비는 1인 9만 원씩이에요. 금요일까지 보내 주세요!', 'Stay is 90k each. Please send by Friday!'), 25, 'tpay'),
      ('@dohyun:test', k('보냈어요 👍', 'Sent 👍'), 20, 'tpay'),
    ],
    unreadFrom: {'tfood': 90, 'tpay': 30},
  );
  b.prefs['topic_bar:$trip'] = '1';

  // 2. Topics as a list first (set by the group's admins for everyone).
  const study = '!study-topics';
  group(
    study,
    k('코딩 스터디', 'Coding study'),
    [
      Member(userId: '@jiho:test', name: k('지호', 'Jiho'), role: 'owner'),
      Member(userId: '@hana:test', name: k('하나', 'Hana'), role: 'admin'),
      const Member(userId: '@me:test', name: 'me', role: 'member'),
      Member(userId: '@minsu:test', name: k('민수', 'Minsu'), role: 'member'),
      Member(userId: '@yeji:test', name: k('예지', 'Yeji'), role: 'member'),
    ],
    Topics(
      on: true,
      view: Topics.listView,
      list: [
        const Topic(id: Topics.general),
        Topic(id: 'tnotice', name: k('공지', 'News'), icon: 'p:pin', color: 5),
        Topic(id: 'tqa', name: k('질문 · 답변', 'Q&A'), icon: 'p:ask', color: 2),
        Topic(id: 'thw', name: k('과제 인증', 'Homework'), color: 1),
        Topic(id: 'tjob', name: k('취업 정보', 'Jobs'), color: 5, closed: true),
      ],
      salt: '3d7b0e94c2a1f586e0b4d9c7a2e61f38',
    ),
    [
      ('@jiho:test', k('스터디방에 오신 걸 환영해요! 주제 목록에서 골라 들어가요.', 'Welcome! Pick a topic from the list.'), 900, null),
      ('@jiho:test', k('이번 주 범위: 정렬 알고리즘 3장까지예요.', 'This week: sorting, up to chapter 3.'), 700, 'tnotice'),
      ('@hana:test', k('목요일 저녁 8시 온라인 모임 있어요.', 'Online meetup Thursday 8 pm.'), 650, 'tnotice'),
      ('@minsu:test', k('퀵 정렬이 왜 평균 n log n인지 잘 모르겠어요 😢', 'Why is quicksort n log n on average? 😢'), 120, 'tqa'),
      ('@hana:test', k('기준값이 대체로 반씩 나누니까 단계가 log n개예요. 단계마다 n번 비교하고요.', 'The pivot splits roughly in half, so log n levels, n compares each.'), 100, 'tqa'),
      ('@yeji:test', k('아하! 그림으로 보니까 이해돼요', 'Got it with the drawing!'), 95, 'tqa'),
      ('@yeji:test', k('3장 문제 다 풀었어요 ✅', 'Finished chapter 3 problems ✅'), 50, 'thw'),
      ('@minsu:test', k('저도 인증해요! 2번이 제일 어려웠어요.', 'Me too! Problem 2 was the hardest.'), 15, 'thw'),
      ('@jiho:test', k('신입 개발자 공고 모음은 여기 올려 둘게요 (관리자만 써요).', 'Junior dev job posts go here (admins only).'), 300, 'tjob'),
    ],
    unreadFrom: {'tqa': 130, 'thw': 60},
  );
}
