// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Look-alike names. The app has the same rules (app/lib/core/trust.dart);
//! `tests::same_as_app` keeps both in step.
//!
//! A name is turned into a "skeleton": lower case, no spaces or dots,
//! letters that look the same folded together (0/o, 1/l/i, rn/m, Cyrillic
//! а/a …), Korean syllables split into their letters. Two names with the
//! same skeleton look the same on a phone screen.

/// Words that only our own accounts may use anywhere in an ID or name.
pub const OURS: &[&str] = &[
    "admin", "official", "burumy", "support", "공식", "부루미", "운영자", "관리자", "고객센터",
];

/// Words people add around a famous name ("haneul_official", "진짜하늘").
const AFFIXES: &[&str] = &[
    "official", "real", "the", "kr", "korea", "tv", "fan", "공식", "진짜", "본인", "계정",
];

const L: &[char] = &[
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ',
    'ㅍ', 'ㅎ',
];
const V: &[char] = &[
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ',
    'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
];
const T: &[char] = &[
    'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ', 'ㅁ', 'ㅂ',
    'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

fn invisible(c: char) -> bool {
    c.is_whitespace()
        || ".,_-·•'\"`~^*+=:;/\\()[]{}<>".contains(c)
        || ('\u{200B}'..='\u{200F}').contains(&c)
        || ('\u{0300}'..='\u{036F}').contains(&c)
        || matches!(c, '\u{2060}' | '\u{FEFF}' | '\u{00AD}' | '\u{3164}' | '\u{115F}' | '\u{1160}')
}

fn fold(c: char) -> char {
    match c {
        '0' | 'ο' | 'о' | 'ө' => 'o',
        '1' | 'i' | '|' | '!' | 'ı' | 'ℓ' | 'ι' | 'і' | 'ӏ' | 'l' => 'l',
        '3' | 'е' | 'ё' => 'e',
        '4' | '@' | 'а' | 'α' => 'a',
        '5' | '$' | 'ѕ' => 's',
        '7' | 'τ' => 't',
        '8' => 'b',
        'р' | 'ρ' => 'p',
        'с' | 'ϲ' => 'c',
        'у' => 'y',
        'х' | 'χ' => 'x',
        'ј' => 'j',
        'ԁ' => 'd',
        'к' | 'κ' => 'k',
        'ν' => 'v',
        'м' => 'm',
        _ => c,
    }
}

/// The look-alike skeleton of a name or ID.
pub fn skeleton(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        // Full-width letters (ａｂｃ) count as plain ones.
        let c = if ('\u{FF01}'..='\u{FF5E}').contains(&c) {
            char::from_u32(c as u32 - 0xFEE0).unwrap_or(c).to_ascii_lowercase()
        } else {
            c
        };
        if invisible(c) {
            continue;
        }
        if ('\u{AC00}'..='\u{D7A3}').contains(&c) {
            let n = c as u32 - 0xAC00;
            out.push(L[(n / 588) as usize]);
            out.push(V[((n % 588) / 28) as usize]);
            if n % 28 > 0 {
                out.push(T[(n % 28 - 1) as usize]);
            }
            continue;
        }
        out.push(fold(c));
    }
    out.replace("rn", "m").replace("vv", "w")
}

/// The famous part of a name: skeleton without numbers at the end and
/// without words like "official" / "공식" at either end.
pub fn core(s: &str) -> String {
    strip_affixes(skeleton(s.trim_end_matches(|c: char| c.is_ascii_digit())))
}

/// Check marks people paste into names to look official.
pub fn has_badge_mark(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, '✓' | '✔' | '☑' | '✅' | '🔵' | '🛡' | '🎖' | '🏅' | '\u{1F5F8}'))
}

/// Who may get a reserved name (header `# kind:` of each list file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// Only our own accounts (admin, support …). Never given away.
    System,
    /// Only the verified real owner (company, body, famous person, place,
    /// game, channel). Free or a verification fee; never sold to others
    /// (that would be cybersquatting / trademark and publicity rights).
    Owner,
    /// Ordinary words and short IDs nobody owns: the company may sell them.
    Sale,
}

impl Claim {
    pub fn code(self) -> &'static str {
        match self {
            Claim::System => "system",
            Claim::Owner => "owner",
            Claim::Sale => "sale",
        }
    }
}

/// One reserved name (name and wide kept for the operator page and logs).
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub claim: Claim,
    /// The list it came from ("global-companies", "short" …).
    pub group: String,
    /// Look-alikes with numbers or "official" around it are blocked too.
    pub wide: bool,
}

/// `name` without "official" / "공식" … at either end (numbers kept).
pub fn bare(s: &str) -> String {
    strip_affixes(skeleton(s))
}

fn strip_affixes(mut k: String) -> String {
    let affixes: Vec<String> = AFFIXES.iter().map(|a| skeleton(a)).collect();
    loop {
        let before = k.len();
        for a in &affixes {
            if k.len() > a.len() {
                if let Some(r) = k.strip_suffix(a.as_str()) {
                    k = r.to_owned();
                }
                if let Some(r) = k.strip_prefix(a.as_str()) {
                    k = r.to_owned();
                }
            }
        }
        if k.len() == before {
            return k;
        }
    }
}

/// All reserved names, ready for fast look-ups.
#[derive(Default)]
pub struct Reserved {
    pub entries: Vec<Entry>,
    exact: std::collections::HashMap<String, usize>,
    wide: std::collections::HashMap<String, usize>,
}

impl Reserved {
    /// Reads list files: `(group, text)`. Each file starts with
    /// `# kind: system|owner|sale` and `# match: core|exact`; names are split
    /// by commas or new lines; `=name` means exact even in a core file, `+name` wide in an exact file.
    pub fn parse(files: &[(&str, &str)]) -> Self {
        let mut r = Reserved::default();
        for (group, text) in files {
            let mut claim = Claim::Owner;
            let mut core_file = false;
            for line in text.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix('#') {
                    let rest = rest.trim();
                    if let Some(k) = rest.strip_prefix("kind:") {
                        claim = match k.trim() {
                            "system" => Claim::System,
                            "sale" => Claim::Sale,
                            _ => Claim::Owner,
                        };
                    } else if let Some(m) = rest.strip_prefix("match:") {
                        core_file = m.trim() == "core";
                    }
                    continue;
                }
                for name in line.split(',') {
                    let name = name.trim();
                    if name.is_empty() {
                        continue;
                    }
                    let (name, wide) = if let Some(n) = name.strip_prefix('=') {
                        (n.trim(), false)
                    } else if let Some(n) = name.strip_prefix('+') {
                        (n.trim(), true)
                    } else {
                        (name, core_file)
                    };
                    r.add(name, claim, group, wide);
                }
            }
        }
        r
    }

    /// Adds one name. `wide` is kept only for names long enough that a
    /// stranger would not pick them by chance (7+ letters, or 3+ Korean
    /// syllables): "samsung2" is an impersonation, "apple2" may be anyone.
    pub fn add(&mut self, name: &str, claim: Claim, group: &str, wide: bool) {
        let hangul = name.chars().filter(|c| ('\u{AC00}'..='\u{D7A3}').contains(c)).count();
        let letters = name.chars().filter(|c| c.is_alphanumeric()).count();
        // "korea119" must not turn into "korea": names ending in a number stay exact.
        let wide = wide && (letters >= 7 || hangul >= 3) && !name.ends_with(|c: char| c.is_ascii_digit());
        let key = bare(name);
        if key.chars().count() < 2 {
            return;
        }
        let i = self.entries.len();
        self.entries.push(Entry { name: name.to_owned(), claim, group: (*group).to_owned(), wide });
        // The first list wins (system before owner before sale).
        self.exact.entry(key).or_insert(i);
        if wide {
            let c = core(name);
            if c.chars().count() >= 4 {
                self.wide.entry(c).or_insert(i);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The reserved entry `name` hits, if any.
    pub fn find(&self, name: &str) -> Option<&Entry> {
        if let Some(i) = self.exact.get(&bare(name)) {
            return Some(&self.entries[*i]);
        }
        self.wide.get(&core(name)).map(|i| &self.entries[*i])
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    /// One of our own words (admin, 공식 …) or a reserved name.
    Reserved { claim: Claim, group: String },
    /// Looks like a badge holder's name or ID.
    LooksLike(String),
    /// Has a check mark in it.
    Mark,
}

impl Verdict {
    pub fn code(&self) -> &'static str {
        match self {
            Verdict::Ok => "",
            Verdict::Reserved { .. } => "reserved",
            Verdict::LooksLike(_) => "lookalike",
            Verdict::Mark => "mark",
        }
    }

    /// owner / sale / system for reserved names, else "".
    pub fn claim(&self) -> &'static str {
        match self {
            Verdict::Reserved { claim, .. } => claim.code(),
            _ => "",
        }
    }

    pub fn group(&self) -> &str {
        match self {
            Verdict::Reserved { group, .. } => group,
            _ => "",
        }
    }

    pub fn is_reserved(&self) -> bool {
        matches!(self, Verdict::Reserved { .. })
    }

    fn ours() -> Self {
        Verdict::Reserved { claim: Claim::System, group: "ours".into() }
    }

    fn of(e: &Entry) -> Self {
        Verdict::Reserved { claim: e.claim, group: e.group.clone() }
    }
}

/// A display name: only check marks and our own words are refused (two
/// people may share a name; the app marks the one without the badge).
pub fn check_display(name: &str) -> Verdict {
    if has_badge_mark(name) {
        return Verdict::Mark;
    }
    let skel = skeleton(name);
    if OURS.iter().any(|w| skel.contains(&skeleton(w))) {
        return Verdict::ours();
    }
    Verdict::Ok
}

/// Short IDs and number IDs: the company sells these (Telegram: 5+ letters
/// free, 4 and fewer only by auction).
fn pattern(name: &str) -> Option<Verdict> {
    let id: String = name.trim().trim_start_matches('@').to_lowercase();
    let n = id.chars().count();
    if n == 0 {
        return None;
    }
    if n <= 4 {
        return Some(Verdict::Reserved { claim: Claim::Sale, group: "short".into() });
    }
    let first = id.chars().next()?;
    if (id.chars().all(|c| c.is_ascii_digit()) && n <= 6) || id.chars().all(|c| c == first) {
        return Some(Verdict::Reserved { claim: Claim::Sale, group: "number".into() });
    }
    None
}

fn badge_check(name: &str, who: Option<&str>, badges: &[(String, String)]) -> Option<Verdict> {
    let c = core(name);
    if c.chars().count() < 2 {
        return None;
    }
    for (u, n) in badges {
        if who.is_some_and(|w| w == u) {
            continue;
        }
        let local = u.trim_start_matches('@').split(':').next().unwrap_or_default();
        if core(n) == c || core(local) == c {
            return Some(Verdict::LooksLike(u.clone()));
        }
    }
    None
}

/// May `who` take the ID `name`? `reserved` = reserved names,
/// `badges` = (user ID, badge name) of every badge holder.
pub fn check(name: &str, who: Option<&str>, reserved: &Reserved, badges: &[(String, String)]) -> Verdict {
    if has_badge_mark(name) {
        return Verdict::Mark;
    }
    // A badge holder may always keep their own name.
    let own = |u: &str| who.is_some_and(|w| w == u);
    if badges.iter().any(|(u, n)| own(u) && skeleton(n) == skeleton(name)) {
        return Verdict::Ok;
    }
    let skel = skeleton(name);
    if OURS.iter().any(|w| skel.contains(&skeleton(w))) {
        return Verdict::ours();
    }
    if let Some(v) = badge_check(name, who, badges) {
        return v;
    }
    if let Some(e) = reserved.find(name) {
        return Verdict::of(e);
    }
    pattern(name).unwrap_or(Verdict::Ok)
}

/// A channel or public group title (대표 2026-11-26: "채널명 그룹방 이름도").
/// Titles aren't unique, so only names with a real owner are refused
/// (companies, bodies, famous people, places, games …) and badge holders'
/// names; ordinary words and short titles are fine. A badge holder may use
/// their own badge name. Private groups among friends are not checked.
pub fn check_room(name: &str, who: Option<&str>, reserved: &Reserved, badges: &[(String, String)]) -> Verdict {
    if has_badge_mark(name) {
        return Verdict::Mark;
    }
    let mine: Vec<&String> = badges.iter().filter(|(u, _)| who.is_some_and(|w| w == u)).map(|(_, n)| n).collect();
    if mine.iter().any(|n| core(n) == core(name) || bare(n) == bare(name)) {
        return Verdict::Ok;
    }
    let skel = skeleton(name);
    if OURS.iter().any(|w| skel.contains(&skeleton(w))) {
        return Verdict::ours();
    }
    if let Some(v) = badge_check(name, who, badges) {
        return v;
    }
    match reserved.find(name) {
        Some(e) if e.claim != Claim::Sale => Verdict::of(e),
        _ => Verdict::Ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badges() -> Vec<(String, String)> {
        vec![("@haneulbyeol:burumy.app".into(), "하늘별".into())]
    }

    #[test]
    fn folds_lookalikes() {
        assert_eq!(skeleton("Haneul_0fficial"), skeleton("haneul.official"));
        assert_eq!(skeleton("ІU"), skeleton("iu"));
        assert_eq!(skeleton("rnina"), skeleton("mina"));
        assert_eq!(skeleton("ｈａｎｅｕｌ"), skeleton("haneul"));
        assert_eq!(skeleton("하늘 별"), "ㅎㅏㄴㅡㄹㅂㅕㄹ");
        assert_eq!(skeleton("하\u{200B}늘별"), skeleton("하늘별"));
    }

    fn list() -> Reserved {
        Reserved::parse(&[
            ("korea-celebs", "# kind: owner\n# match: core\n아이유, bts, sonheungmin, =twice\n"),
            ("global-companies", "# kind: owner\n# match: core\nsamsung, =apple, google\n"),
            ("premium-words", "# kind: sale\n# match: exact\nnews, casino, love\n"),
        ])
    }

    #[test]
    fn checks() {
        let r = list();
        let b = badges();
        let owner = |g: &str| Verdict::Reserved { claim: Claim::Owner, group: g.into() };
        assert_eq!(check("admin2", None, &r, &b).claim(), "system");
        assert_eq!(check("burumy_help", None, &r, &b).claim(), "system");
        assert!(check("하늘별공식", None, &r, &b).is_reserved());
        assert_eq!(check("하늘별", None, &r, &b), Verdict::LooksLike("@haneulbyeol:burumy.app".into()));
        assert_eq!(check("haneu1byeol99", None, &r, &b), Verdict::LooksLike("@haneulbyeol:burumy.app".into()));
        assert_eq!(check("하늘별", Some("@haneulbyeol:burumy.app"), &r, &b), Verdict::Ok);
        assert_eq!(check("B.T.S", None, &r, &b), owner("korea-celebs"));
        assert_eq!(check("진짜아이유", None, &r, &b), owner("korea-celebs"));
        assert_eq!(check("민지 ✔", None, &r, &b), Verdict::Mark);
        assert_eq!(check("kimminji", None, &r, &b), Verdict::Ok);
        // Long owner names: numbers and look-alikes blocked too.
        assert_eq!(check("sonheungmin7", None, &r, &b), owner("korea-celebs"));
        assert_eq!(check("s0nheungmin_real", None, &r, &b), owner("korea-celebs"));
        assert_eq!(check("s0nheungmin_official", None, &r, &b).claim(), "system");
        assert_eq!(check("samsung_kr", None, &r, &b), owner("global-companies"));
        // Short or "=" names: only the name itself (and "official" around it).
        assert_eq!(check("apple", None, &r, &b), owner("global-companies"));
        assert_eq!(check("the_apple", None, &r, &b), owner("global-companies"));
        assert_eq!(check("applepie", None, &r, &b), Verdict::Ok);
        assert_eq!(check("apple2024", None, &r, &b), Verdict::Ok);
        assert_eq!(check("twice", None, &r, &b), owner("korea-celebs"));
        assert_eq!(check("twice_a_day", None, &r, &b), Verdict::Ok);
        // Words for sale: only the word.
        assert_eq!(check("casino", None, &r, &b).claim(), "sale");
        assert_eq!(check("lovely123", None, &r, &b), Verdict::Ok);
        assert_eq!(check("love123", None, &r, &b), Verdict::Ok);
        // Short and number IDs.
        assert_eq!(check("leo", None, &r, &b).group(), "short");
        assert_eq!(check("abcd", None, &r, &b).group(), "short");
        assert_eq!(check("leo12", None, &r, &b), Verdict::Ok);
        assert_eq!(check("777777", None, &r, &b).group(), "number");
        assert_eq!(check("aaaaaaa", None, &r, &b).group(), "number");
        assert_eq!(check("1234567", None, &r, &b), Verdict::Ok);
    }

    #[test]
    fn room_titles() {
        let r = list();
        let b = badges();
        assert!(check_room("Samsung", None, &r, &b).is_reserved());
        assert_eq!(check_room("BTS TV", None, &r, &b).claim(), "owner");
        assert_eq!(check_room("손흥민", None, &r, &b), Verdict::Ok, "Hangul names come from the Hangul list");
        assert_eq!(check_room("뉴스", None, &r, &b), Verdict::Ok);
        assert_eq!(check_room("news", None, &r, &b), Verdict::Ok, "ordinary words are fine as titles");
        assert_eq!(check_room("우리 반", None, &r, &b), Verdict::Ok, "short titles are fine");
        assert_eq!(check_room("하늘별", None, &r, &b), Verdict::LooksLike("@haneulbyeol:burumy.app".into()));
        assert_eq!(check_room("하늘별 공식", Some("@haneulbyeol:burumy.app"), &r, &b), Verdict::Ok);
        assert!(check_room("부루미 공지", None, &r, &b).is_reserved());
    }

    /// The same cases are in app/test/trust_test.dart.
    #[test]
    fn same_as_app() {
        for (a, want) in SHARED {
            assert_eq!(skeleton(a), *want, "{a}");
        }
    }

    pub const SHARED: &[(&str, &str)] = &[
        ("Haneul_0fficial", "haneulofflclal"),
        ("rnina", "mlna"),
        ("하늘 별", "ㅎㅏㄴㅡㄹㅂㅕㄹ"),
        ("ІU", "lu"),
        ("ｂｔｓ", "bts"),
        ("vvow", "wow"),
    ];
}
