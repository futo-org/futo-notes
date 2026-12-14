# Localization — Spec

Shared UI text, user-facing errors, authored native-shell text, and the embedded
editor resolve from the catalogs on desktop, Android, and iOS.

## Scope

- A catalog localizes the application UI. It does not promise a complete workflow
  for its language. Search tokenization, IME acceptance, locale-aware word
  selection, and non-ASCII tag rules remain separate work.
- Localized UI includes visible labels, navigation, settings, menus, tooltips,
  alerts, toasts, errors, empty states, permission explanations, accessibility
  text, editor controls, share-sheet titles, and other text authored by FUTO
  Notes.
- The operating system continues to own and localize its own text. Text that FUTO
  Notes must provide to an operating-system surface is sourced from the shared
  catalog and generated into that platform's required resource format.
- Note content, filenames, note titles, tags, URLs, identifiers, protocols, test
  data, diagnostics, logs, and crash payloads are not translated. Debug-only
  controls and other authored application UI are localized; errors thrown by
  those controls remain fixed English diagnostics. **Exception:** the experimental
  chat screens and Settings section are hardcoded English, with no catalog keys
  ([chat-with-notes.md](chat-with-notes.md)). _(iOS)_
- Right-to-left language metadata mirrors application chrome. It does not change
  the direction of user-authored note content.
- _(Android)_ Catalog text keeps the interface's direction even when it starts
  with a right-to-left value: "{device} should unlock in a moment." with a
  Persian device name stays an English sentence, the name on the left. Only
  user data opts into its own direction. →
  apps/android/app/src/main/java/com/futo/notes/ui/theme/Type.kt `userText`,
  apps/android/app/src/androidTest/java/com/futo/notes/ui/RtlUserTextTest.kt `anEnglishMessageThatStartsWithAPersianValueStaysLeftToRight`

## Authored catalogs

- `languages/<language-tag>.json` is the only authored source for UI text on all
  platforms. Each file is UTF-8 JSON and its canonical BCP 47 filename is its
  language tag.
- A catalog contains the exact root envelope and message shapes defined by
  [`languages/catalog.schema.json`](../../languages/catalog.schema.json).
  [`languages/README.md`](../../languages/README.md) is the authoring guide.
- Catalog metadata consists only of `englishName`, `nativeName`, `direction`,
  and `aliases`. `direction` is `ltr` or `rtl`. Aliases are explicit requested-tag overrides.
  Each alias receives the catalog's generated Android and iOS resources but does
  not become a separate in-app language choice.
- Authored catalogs use nested objects. Call sites use literal, dot-separated
  paths such as `settings.language.heading`; the loader may flatten them
  internally.
- Adding a structurally valid catalog file is the only required source change for
  a language. Build generation bundles it on every platform, adds it to desktop
  and Android choices, and updates Android and iOS supported-language metadata.
  There is no language registry or separately advertised-language state.
- Every structurally valid catalog appears as an available language even when it
  is incomplete. Missing messages use the fallback rules below.
- English is the source catalog and final message fallback. It declares the
  placeholder names that translations may use.
- The catalog set is English (`en`), German (`de`), Spanish (`es`), French (`fr`),
  Korean (`ko`), and Simplified Chinese (`zh-Hans`). Desktop and Android show System,
  English, Français, Deutsch, 한국어, 简体中文, and Español.

## Message paths

- Every path segment uses lower camel case. The first segment owns the feature,
  intermediate segments add context, and the leaf states the message's meaning or
  role. A path has no required depth.
- Paths describe meaning, not current English text, widget position, or a numbered
  message. A group cannot also be a message.
- Platforms use the same path for the same semantic promise. A platform-specific
  path names the exact platform at the divergence point, such as
  `settings.language.ios.openSystemSettings`.
- A path is reused only when its semantic meaning is identical. The `common`
  group is reserved for intentionally universal behavior, not coincidentally
  equal English text.
- Call sites and generated manifests contain full literal paths. They do not
  construct paths dynamically. Version 1 has no generated key constants.
- A path rename or deletion changes every call site and catalog in the same
  change. Obsolete path aliases are not retained.
- A visible-text control lets the operating system derive its accessible name.
  Icon-only and custom controls use dedicated `accessibilityLabel` paths, and
  extra explanation uses `accessibilityHint`. Custom UI may reuse its visible
  text path when the accessible value must be identical.

> **Gap:** iOS's Back and More icon buttons carry no catalog-backed
> `accessibilityLabel`, and the macOS/Tauri permission prompts are still hardcoded
> English rather than catalog-resolved.

> **Gap:** Future-language correctness is only partial. A right-to-left interface
> language is not yet applied to embedded note content.

## Message values

- A message leaf is either a non-empty plain string or a plural object containing
  exactly `plural` and `variants`.
- Plain strings use `{lowerCamelCase}` placeholders. Arguments are strings or
  numbers. Inserted values are never parsed as templates.
- A value returned by a localization formatter, such as
  `localizedRelativeTime`, may be passed through a placeholder. It remains one
  formatted value rather than a recursive message reference.
- `{{` and `}}` write literal braces. For example, `Write {{count}}` renders as
  `Write {count}`.
- Messages are plain text. They contain no HTML, Markdown, styling, leading or
  trailing whitespace, or whitespace-only values. Newlines are allowed.
- A message contains its own punctuation and forms a complete thought. Callers do
  not concatenate translated sentence fragments.
- A plural argument is a nonnegative integer and selects a cardinal plural.
  Exact variants such as `=0` are checked before its CLDR category.
- Plural variants may use exact nonnegative integer selectors and the CLDR
  categories `zero`, `one`, `two`, `few`, `many`, and `other`. `other` is
  required; all other variants are optional. A translation may add categories
  required by its language.
- If the selected category is absent, the same message's `other` variant is used.
  Nested plurals, gender or select variants, ordinals, recursive message
  references, and date, currency, or unit syntax are not supported.
- Numbers inserted into a message are formatted for the effective language and
  the device's regional preferences. Plural selection uses the raw integer before
  that formatting.
- The UI receives the final plain string. Existing controls retain their own
  typography, color, layout, and other presentation properties.

## Localization module

- The module's lookup interface is
  `localizedText(path, arguments?) -> plain string`. Lookup is synchronous and
  performs no I/O.
- `arguments` is an optional map from placeholder names to string or number
  values.
- A caller does not pass a language, plural category, fallback, or English source
  string. The catalog decides whether a path is plain or plural; there is no
  separate plural lookup.
- The module exposes a read-only `effectiveLanguage` object and an
  `availableLanguages` list. Each language object contains only `tag`,
  `nativeName`, and `direction`; aliases remain internal.
- The module does not expose raw catalogs, `hasKey`, or mutable language selection.
  Platform adapters own selection because their lifecycle rules differ.
- Adapters expose localization as reactive state. A language change invalidates
  visible UI and replaces text immediately.
- UI state never persists translated output. Delayed UI such as dialogs, toasts,
  and visible errors stores a semantic descriptor containing `path` and
  `arguments`, or a structured error code, and resolves it when rendered.
- User-facing failures are localized from stable error codes. The underlying
  Rust or platform diagnostic and every crash report remain in English.
  Diagnostics never include localization argument values or private note titles.

## Language selection

- Language selection is local to one device and never syncs with notes.
- System is the first choice. Other choices display each catalog's `nativeName`
  and sort by `englishName` with English platform collation. They use no flag or
  translated exonym.
- Changing language updates all visible application text immediately, including
  open dialogs, errors, accessibility text, and editor controls. It does not
  change note content, filenames, search behavior, or sort behavior.
- Desktop provides an in-app dropdown. It applies the selection reactively and
  saves it as a local preference. If saving fails, the session keeps the selected
  language and shows a localized warning.
- Desktop resolves System at launch and whenever the app returns to the
  foreground. It does not poll. A stored language that is invalid or no longer
  available becomes System, and desktop saves that correction.
- Android provides an in-app dropdown on every supported release. Selecting System
  clears the override. On Android 13+ it reads and writes the operating system's
  per-app language setting, so a change made in Android's settings and a change
  made in the app share one source of truth. Android 9-12 have no per-app locale
  to share, so the app stores the choice itself and applies it the same way. →
  AppLanguageController.kt _(Android)_
- Android applies a language change in place. `MainActivity` declares the `locale`,
  `layoutDirection` and `screenLayout` configuration changes — all three, because a
  locale change dirties the layout-direction bits inside `screenLayout` and one
  undeclared bit relaunches the activity anyway — so the operating system delivers
  the change to the running activity. Nothing is recreated: the route, open note,
  cursor, and draft all survive, and the Compose tree, the native editor's toolbar
  and dialogs included, re-reads the catalog in place. This holds for a selection
  made in the app and for a change made in Android's settings, which the running
  activity picks up as a configuration change (`appLanguage.refresh()`). →
  AndroidManifest.xml / LocalLocalization.kt / MainActivity.kt _(Android)_
- A language selected in the app's dropdown settles the open editor's draft first
  (`checkpointNativeEditors`); if settling fails, the language does not change and a
  localized save error appears. A change made in Android's settings is not gated
  this way. → MainActivityVault.kt `selectLanguage` _(Android)_
- Android's language row shows the catalog actually in effect, so a regional
  override such as `en-US` reads as English rather than falling back to System. →
  AppLanguageController.kt / AndroidLocalizationTest.kt _(Android)_
- iOS provides no in-app dropdown. Its Language row opens FUTO Notes in system
  Settings, where the operating system owns selection. Returning to the app or
  relaunching resolves the change immediately and preserves the existing
  background draft behavior.
- iOS itself decides whether that system Settings page offers a per-app language
  choice: the row appears only while the device lists more than one preferred
  language, so a single-language device sees no Language row and the app follows
  that one language. This is operating-system behavior, not an app setting. →
  SettingsView.swift _(iOS)_
- The generated `<language-tag>.lproj/InfoPlist.strings` resources are what
  advertise the app's supported languages to iOS, so the per-app Language page
  lists every catalog once the operating system shows the row. →
  generate-native-language-resources.mjs / LocalizationTests.swift _(iOS)_
- Android and iOS let the operating system discard an override for a catalog that
  is no longer available.

## Language matching and message fallback

- Language matching is fully offline. Desktop uses bundled `Intl` and Unicode
  data, Android uses bundled ICU data, iOS uses ICU4X data compiled into the
  existing Rust library, and every catalog is bundled with the app.
- System reads the operating system's ordered preferred-language list and tries
  each entry before falling back to English.
- A requested tag is canonicalized, then matched to an exact catalog filename,
  then to an explicit catalog alias.
- If neither match exists, requested and available tags are maximized with
  Unicode CLDR likely-subtag data. Candidates must keep the same base language
  and the same known script. A generic compatible catalog is preferred. Without
  one, a match is used only when exactly one compatible candidate remains.
- The matcher never guesses between multiple regional candidates; an explicit
  alias is required. It never crosses known scripts, so `zh-Hant` cannot select
  `zh-Hans`.
- With only `en` and `zh-Hans`, `zh`, `zh-CN`, and `zh-SG` select `zh-Hans`;
  `zh-TW` and `zh-Hant` continue to the next preferred language or English; and
  `en-US` selects `en`.
- A missing message falls back through the effective catalog, a real compatible
  generic catalog when present, and English. If English also lacks the message,
  the semantic path is displayed.
- A fallback plural uses the plural rules of the catalog that supplied the
  message. An English fallback therefore uses English rules. Text direction
  remains that of the effective selected language.

## File sizes and relative time

- File sizes use decimal units: 1 KB is 1,000 bytes. `localizedFileSize(bytes)`
  selects bytes, kilobytes, megabytes, gigabytes, or terabytes; scales the value;
  rounds to at most one decimal place with exact half steps rounded up; removes
  trailing zeros; formats the number with platform language-region rules; and
  resolves the catalog pattern.
- Catalog paths `units.fileSize.byte`, `kilobyte`, `megabyte`, `gigabyte`, and
  `terabyte` own the unit text, placement, and spacing. Their argument is
  `{value}`. Examples are 999 bytes → `999 B`, 1,000 bytes → `1 KB`, and 1,500
  bytes → `1.5 KB` in English.
- Relative-time wording comes from `time.relative.now` and plural messages under
  `time.relative.past` and `time.relative.future` for `minute`, `hour`, `day`,
  `month`, and `year`. The past-day and future-day messages use exact `=1`
  variants for the localized equivalents of “yesterday” and “tomorrow”. Version
  1 has one natural-language presentation, not separate short and long styles.
- `localizedRelativeTime(timestamp)` uses `now` below 60 seconds, minutes below
  60 minutes, hours below 24 hours, days below 30 days, months below 365 days,
  and years thereafter.
- The platform owns numeric formatting, numbering system, calendar, time zone,
  12-hour or 24-hour preference, and any future absolute date or time formatting.
  The selected application language is combined with the device's regional
  preferences.
- Stored timestamps, filenames, protocols, and crash dates remain
  language-independent. Version 1 adds no currency, percentage, or general
  absolute-date formatter without a real caller.
- `localizedAbsoluteDate(timestamp)` and `localizedYear(timestamp)` are that
  formatter, added with their caller: the License card's "Valid until {date}"
  and "Expired {date}", and its `since` field (license.md — the card stopped
  rendering a since row on 2026-09-18 and the ambient label stopped naming a
  date on 2026-09-21, but `licenseCardModel` still formats it). The date
  uses `Intl.DateTimeFormat` `dateStyle: 'medium'`, which names the month rather
  than numbering it, so a date is not read day-first by one locale and
  month-first by another. **A year is a date field, not a number** — through the
  number formatter it would render grouped ("2,026"), so it has its own
  year-only formatter. → `src/shared/localization/localization.ts`,
  `localization.test.ts` "formats a year as a year, never as a grouped number"
- `localizedYear` has had **no caller on any platform since 2026-09-16**, when
  the License card replaced its bare purchase year with a full date (license.md).
  It is kept rather than deleted as part of a copy change: it is a three-platform
  API with its own lock on each, so removing it is its own change on all three.

- The device's regional preferences are the only source of regional formatting. A
  selected interface language never supplies a region of its own: with no regional
  tag, all three platforms format with the region-less selected tag, so requesting
  `en-IN` groups as `1,234,567`, not `12,34,567`.
  → tests/localization/cases.json (the cases that omit `regionalLanguageTag`)

## Editor integration

- The host gives the embedded editor the effective language. A language change
  reconfigures editor labels without reloading the note or changing its content.
- FUTO editor text resolves through the same shared catalog and language matcher.
- The shared toolbar manifest carries a localization path instead of an English
  label. The Swift and Kotlin toolbars read that path from the Rust manifest, while
  command identity, order, visibility, icons, and behavior remain unchanged.
- iOS plural selection is a narrow synchronous ICU4X operation exposed through
  the existing Rust FFI. It does not create another Rust crate or a second UI
  string catalog.

## Failure behavior and checks

- A release build never crashes or returns blank text because a catalog is bad.
  Invalid non-English JSON, root shape, or required metadata skips that language
  and logs once. An invalid message leaf is ignored and falls back normally.
- A missing translation falls back silently. A missing English path displays the
  semantic path. If English is entirely unusable, the app still starts and
  displays semantic paths.
- A missing required argument leaves its placeholder visible and logs once. An
  invalid plural argument displays the semantic path and logs once.
- Catalog diagnostics are English, include the language tag, message path, and
  error type, omit argument values, and emit once per distinct problem rather
  than once per render.
- One blocking catalog test scans every catalog, collects every error, and reports
  all breaking files together. Each error names its filename, message path when
  available, and reason; the test does not stop at the first bad catalog.
- The blocking test rejects invalid JSON, duplicate keys, invalid BCP 47
  filenames, missing or invalid metadata, alias collisions, invalid nested
  shapes, empty or whitespace-padded messages, malformed braces or placeholders,
  unsupported placeholder names, invalid plural categories or exact selectors,
  plurals without `other`, and translated placeholders not declared by English.
- A separate audit reports missing and extra messages, translation
  completeness, translations that omit English placeholders, likely stale
  translations, and other translation-quality warnings. It is blocking and part
  of the release gate: every committed catalog translates every English message.
- Formatter and adapter behavior tests are blocking. Their shared, data-only
  vectors live in `tests/localization/cases.json`; the fixture is not an
  implementation or a formatter.
- The runtime tolerates an incomplete catalog (the fallback rules above), and
  every value a catalog contains must be executable and safe. Both the syntax and
  structure test and the completeness audit are blocking.
- Catalog files are edited directly in the repository. Machine translation during
  development is allowed. Version 1 requires no translation command, service,
  pseudolocalization system, or fluent-speaker review.
