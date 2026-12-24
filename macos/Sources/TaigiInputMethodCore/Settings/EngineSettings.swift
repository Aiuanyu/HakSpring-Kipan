// The settings the engine renders under and their fresh-install defaults.

/// What the user types: one of the two romanizations, or TPS (方音符號) on
/// the Zhuyin key positions (`docs/architecture/desktop-tps-roadmap.md` D1).
/// Raw values are desktop-core's `InputMode` spellings, which the key path
/// reads from the settings snapshot.
enum InputMode: String, CaseIterable, Sendable {
    case tl
    case poj
    case tps

    /// The Input Script picker's label for this mode — also what a switch
    /// flashes, so the HUD names the mode in the words the pane uses.
    var displayNameKey: StringKey {
        switch self {
        case .tl: .settingsTlMode
        case .poj: .settingsPojMode
        case .tps: .settingsTpsMode
        }
    }
}

/// Hakfa fork: which lect (腔) the dictionary answers in. Raw values are the lect's Hakfa
/// self-names, desktop-core's `Lect::raw` (`settings/choices.rs`), which reads the stored value
/// from the settings snapshot and sends the code on `DictionarySourceToggles.lect`.
/// Order = the cycle shortcut's order ("四南海大平安").
enum Lect: String, CaseIterable, Sendable {
    case xiien
    /// 南四縣: a lect of its own, second in the pane (USER 2026-10-25: the South Sixian community
    /// fought for a sixth place in the MOE dictionary, so it is never folded under 四縣).
    case namxiian
    case hoiliug
    case taibu
    case ngiaupin
    case zhioon

    /// The lect the cycle shortcut steps to among the `available` ones, round again from the end
    /// (desktop-core `Lect::next_among`). Itself when nothing else is available.
    func next(among available: [Lect]) -> Lect {
        let all = Self.allCases
        let start = all.firstIndex(of: self) ?? all.startIndex
        for step in 1 ... all.count {
            let candidate = all[(start + step) % all.count]
            if available.contains(candidate) {
                return candidate
            }
        }
        return self
    }

    /// How this lect says 羅馬字 in HagPinPlus — the readings of 羅、馬、字 in its dictionary,
    /// run together (四縣／南四縣 lǒ·má·sii, 海陸 lo·mà·sīi, 大埔 lǒ·mā·sìi, 饒平 lo·mǎ·síi,
    /// 詔安 lòo·mǎ·cu). The HUD that names the script pair puts it in brackets.
    var romanScriptName: String {
        switch self {
        case .xiien, .namxiian: "Lǒmásii"
        case .hoiliug: "Lomàsīi"
        case .taibu: "Lǒmāsìi"
        case .ngiaupin: "Lomǎsíi"
        case .zhioon: "Lòomǎcu"
        }
    }

    /// `text` with the 四縣 spelling of 羅馬字 (what the Hakfa UI strings are written with) changed to
    /// this lect's. Text without it is unchanged, so other display languages pass through.
    func localizingRomanScriptName(in text: String) -> String {
        text.replacingOccurrences(of: Lect.xiien.romanScriptName, with: romanScriptName)
    }

    /// The lect code the dictionary and the user-data files use (desktop-core `Lect::code`).
    var code: UInt32 {
        switch self {
        case .xiien: 1
        case .namxiian: 6
        case .hoiliug: 2
        case .taibu: 3
        case .ngiaupin: 4
        case .zhioon: 5
        }
    }

    /// What the mode flash says: the Chinese name with its HagPinPlus in brackets, the same shape
    /// as the other HUD texts (`諸夏字 (Lǒmásii)`), so it reads the same in every display
    /// language. Syllable separator "None" with the apostrophe rule: `Xi'ien` (xi + ien), `Zhiô'ǒn` (zhiô + ǒn).
    var displayName: String {
        switch self {
        case .xiien: "四縣 (Xi'ien)"
        case .namxiian: "南四縣 (Nǎm Xi'ian)"
        case .hoiliug: "海陸 (Hóiliug)"
        case .taibu: "大埔 (Tàibū)"
        case .ngiaupin: "饒平 (Ngiaupin)"
        case .zhioon: "詔安 (Zhiô'ǒn)"
        }
    }
}

/// What asked for an input-mode change — desktop-core's `InputModeRequest`,
/// which answers it (`SettingsStore.switchInputMode(_:)`).
enum InputModeSwitch: Sendable, Equatable {
    /// The Input Script picker chose this mode.
    case pick(InputMode)
    /// Switch Romanization: TL ↔ POJ; from TPS, to the romanization not last
    /// used.
    case toggleRomanization
    /// Switch TPS: into TPS, or back to the romanization last used.
    case toggleTps
}

/// How the candidate window renders the `(Hanji, romanization)` pair: both scripts
/// side by side (the swap setting decides which leads), each script as its own
/// adjacent cell (Hanji with Romanization; desktop-core's
/// `composing/presentation.rs`), or the romanization alone.
///
/// Raw values are the storage contract every platform shares
/// (`docs/architecture/behavioral-invariants.md` §42) — the same
/// convention `isHanjiFirst` follows, so a future
/// settings transfer carries one vocabulary.
/// CROSS-PLATFORM INVARIANT — mirrors ios/Sources/TaigiKeyboard/Settings/SettingsModels.swift
/// `CandidateDisplayMode` and the Android `CandidateDisplayMode.storageValue`.
/// Drift changes which mode a transferred setting resolves to.
enum CandidateDisplayMode: String, CaseIterable, Sendable {
    case sideBySide
    case combined
    case romanOnly

    /// Whether the cell shows any Hanji — `false` only under `.romanOnly`.
    var showsHanji: Bool {
        self != .romanOnly
    }

    /// Effective both-scripts output flag for a stored switch.
    /// CROSS-PLATFORM INVARIANT — mirrors iOS / Android / desktop-core.
    func effectiveOutputBothScripts(stored: Bool) -> Bool {
        stored && showsHanji
    }

    /// Whether a typed punctuation key becomes full-width (`，` for `,`) for a
    /// stored swap flag.
    /// CROSS-PLATFORM INVARIANT — mirrors desktop-core
    /// `CandidateDisplayMode::effective_full_width_punctuation`, iOS, and Android.
    func effectiveFullWidthPunctuation(stored: Bool) -> Bool {
        stored && showsHanji
    }

    /// The mode after this one, in the order the Appearance picker lists them, and
    /// round again from the end — what the cycle shortcut steps through, so
    /// the key and the picker agree on what "next" is.
    var next: CandidateDisplayMode {
        let all = Self.allCases
        let index = all.firstIndex(of: self) ?? all.startIndex
        return all[(index + 1) % all.count]
    }

    /// The picker row's label for this mode — also what the cycle shortcut
    /// flashes, so the HUD names the mode in the words the pane uses.
    var displayNameKey: StringKey {
        switch self {
        case .sideBySide: .settingsCandidateDisplayModeSideBySide
        case .combined: .settingsCandidateDisplayModeCombined
        case .romanOnly: .settingsCandidateDisplayModeRomanOnly
        }
    }

    /// Whether the swap shortcut writes the stored swap — exactly where Hanji
    /// is on screen. Under `.combined` the cells are split per script, so the
    /// shortcut only picks the punctuation width (USER 2026-09-13: "Hanji with Romanization needs an
    /// isTranslateSwapped button"); `.romanOnly` leaves it inert and the stored
    /// swap waits for the way back.
    var allowsSwapToggle: Bool {
        showsHanji
    }
}

/// How the rendered romanization separates syllables (Syllable Separator,
/// `behavioral-invariants.md` §49): the dictionary hyphen (`tâi-uân`), a space
/// (`tâi uân`), or nothing (`tâiuân`). The engine rewrites the romanization
/// itself; desktop-core reads the stored raw value through its key-path
/// snapshot (`key_path.rs`).
/// CROSS-PLATFORM INVARIANT — mirrors ios/Sources/TaigiKeyboard/Settings/SettingsModels.swift
/// `SyllableSeparator`, the Android `SyllableSeparator.storageValue` and
/// desktop-core `SyllableSeparator::raw`. Drift changes which choice a stored
/// value resolves to.
enum SyllableSeparator: String, CaseIterable, Sendable {
    case hyphen
    case space
    /// Raw `none`; spelled out in Swift so it never reads as `Optional.none`.
    case noSeparator = "none"

    /// The picker row's label.
    var displayNameKey: StringKey {
        switch self {
        case .hyphen: .desktopTelexGuideHyphen
        case .space: .settingsSyllableSeparatorSpace
        case .noSeparator: .settingsSyllableSeparatorNone
        }
    }
}

/// Hakfa fork: how Annotate in Brackets writes the pair of scripts, one choice per lead order
/// (`annotationTemplateHanjiFirst` / `annotationTemplateRomanFirst`). `X` leads, `Y` annotates.
/// CROSS-PLATFORM INVARIANT — mirrors desktop-core `BracketTemplate::raw` and the Android
/// `BracketTemplate.storageValue`; desktop-core reads the stored raw value through its key-path
/// snapshot (`key_path.rs`) and previews it in the candidate cell.
enum BracketTemplate: String, CaseIterable, Sendable {
    /// `X [Y]`
    case square
    /// `X (Y)`
    case round
    /// `X {Y}`
    case curly
    /// `<ruby>X<rt>Y</rt></ruby>`
    case ruby

    /// The picker row: the template with `X`, `Y` standing for the lead and the annotation.
    var exampleLabel: String {
        switch self {
        case .square: "X [Y]"
        case .round: "X (Y)"
        case .curly: "X {Y}"
        case .ruby: "<ruby>X<rt>Y</rt></ruby>"
        }
    }

    /// What the template writes for a lead `x` annotated by `y` (the engine's `AnnotationTemplate::wrap`).
    func sample(lead x: String, annotation y: String) -> String {
        switch self {
        case .square: "\(x) [\(y)]"
        case .round: "\(x) (\(y))"
        case .curly: "\(x) {\(y)}"
        case .ruby: "<ruby>\(x)<rt>\(y)</rt></ruby>"
        }
    }

    /// Steps the template through its picker order: square → round → curly → ruby → square.
    var next: BracketTemplate {
        let all = Self.allCases
        let index = all.firstIndex(of: self) ?? all.startIndex
        return all[(index + 1) % all.count]
    }
}

/// What a fresh install composes under: the default table `SettingsStore.Keys`
/// reads its engine-setting defaults from. Desktop-core reads the settings
/// themselves, from the snapshot each request carries
/// (`DesktopCoreRuntime.settingsSnapshot`); `DesktopCoreRuntimeTests` pins its
/// defaults to these.
struct EngineSettings: Sendable {
    let inputMode: InputMode

    /// The STORED swap (`isTranslateSwapped`): whether a cell leads with — and
    /// commits — the Hanji. Its readers take it through the display mode
    /// (§42): desktop-core's `SettingsDocument::engine_settings` for the
    /// candidate lead, `effective_full_width_punctuation` for the width.
    /// CROSS-PLATFORM INVARIANT — defaults ON on every platform (§48): iOS
    /// `SharedSettings.isHanjiFirstKey`, Android `PrefHelper.storedIsHanjiFirst`,
    /// desktop-core `EngineSettings::DEFAULT`. Drift changes what a fresh
    /// install commits.
    let isHanjiFirst: Bool

    /// Annotate in Brackets (`output_both_scripts` on the wire): when on, committing
    /// a Hanji-first composition appends the romanization in brackets (e.g. `發燒 (fàdséu)`).
    /// CROSS-PLATFORM INVARIANT — mirrors iOS `SharedSettings.isOutputBothScripts`.
    let isOutputBothScripts: Bool

    /// How the candidate window renders the pair. Sent to the engine as
    /// `AppConfig.candidate_display_mode`, which is what collapses
    /// same-romanization rows under `.romanOnly`
    /// (`engine/composing/src/requests.rs`, `engine/nextword/src/filter.rs`).
    /// CROSS-PLATFORM INVARIANT — mirrors ios/Sources/TaigiKeyboard/Settings/EngineSettings.swift
    /// `candidateDisplayMode`, which defaults it to side-by-side. Drift changes
    /// what a fresh install's candidate cells show.
    let candidateDisplayMode: CandidateDisplayMode

    /// §34/S22 — when on, TL/POJ composing surfaces the preedit literal as the
    /// index-0 candidate so mixed-script writing commits the romanization in one keystroke, and
    /// Return on a fresh bar writes what was typed. The bridge inverts it into
    /// `FetchAtPos.literal_roman_candidate_disabled`.
    /// CROSS-PLATFORM INVARIANT — mirrors `isLiteralRomanCandidateEnabled` in
    /// ios/Sources/TaigiKeyboard/Settings/SharedSettings.swift and
    /// `literalRomanCandidateEnabled` in android/…/ime/settings/PrefHelper.kt;
    /// every platform defaults it OFF (USER 2026-10-02).
    /// Drift changes which candidate leads the list on a fresh install.
    let isLiteralRomanCandidateEnabled: Bool

    /// Syllable Separator (`behavioral-invariants.md` §49) — sent as
    /// `AppConfig.syllable_separator` on every request.
    /// CROSS-PLATFORM INVARIANT — mirrors `syllableSeparator` in
    /// ios/Sources/TaigiKeyboard/Settings/SharedSettings.swift and
    /// android/…/ime/settings/PrefHelper.kt, both `hyphen`.
    let syllableSeparator: SyllableSeparator

    /// Nasal mark in POJ capitals (`behavioral-invariants.md` §53) — the POJ nasal marker follows
    /// the case of the letters before it (`SIÂᴺ`); off, it is always `ⁿ`.
    /// Sent inverted as `AppConfig.force_lowercase_nasal_marker` on the base
    /// config.
    /// CROSS-PLATFORM INVARIANT — mirrors `isNasalMarkerUppercaseEnabled` in
    /// ios/Sources/TaigiKeyboard/Settings/SharedSettings.swift and
    /// `nasalMarkerUppercaseEnabled` in android/…/ime/settings/PrefHelper.kt, all ON.
    let isNasalMarkerUppercaseEnabled: Bool

    /// Whether the user's own dictionary contributes candidates. Gates the
    /// lookup itself, not just the display: with it off nothing is read from
    /// `custom_dictionary.db` (`FetchAtPos.custom_dictionary_disabled`).
    /// CROSS-PLATFORM INVARIANT — mirrors ios/Sources/TaigiKeyboard/Settings/SharedSettings.swift:51,
    /// which defaults it ON.
    let isCustomDictEnabled: Bool

    /// Hakfa fork: the Annotate in Brackets template when the Hanji leads / when the romanization
    /// leads. Not read by Swift — desktop-core reads the stored raw values from the snapshot.
    let annotationTemplateHanjiFirst: BracketTemplate
    let annotationTemplateRomanFirst: BracketTemplate

    /// Which bundled dictionaries the engine may draw candidates from. Reaches
    /// the engine as `FetchAtPos.toggles`, which it resolves into its source
    /// filter.
    let dictionarySources: DictionarySourceToggles

    /// What a fresh install types with. Every value matches the iOS and Android
    /// default for the same setting, so someone using two of the four platforms
    /// gets the same composition and the same candidate order out of the box.
    ///
    /// Hanji-first since 2026-09-18 (USER: "by default Hanji is output first, that is, Hanji is the
    /// title and romanization is the subtitle"): the stored swap is on.
    static let defaults = EngineSettings(
        inputMode: .tl,
        isHanjiFirst: true,
        isOutputBothScripts: false,
        candidateDisplayMode: .sideBySide,
        isLiteralRomanCandidateEnabled: false,
        syllableSeparator: .noSeparator,
        isNasalMarkerUppercaseEnabled: true,
        isCustomDictEnabled: true,
        annotationTemplateHanjiFirst: .square,
        annotationTemplateRomanFirst: .square,
        dictionarySources: .defaults,
    )
}
