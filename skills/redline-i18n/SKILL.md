---
name: redline-i18n
description: Use whenever a player-facing string is added or changed, or when adding a locale — Redline ships English and Spanish together and the simulation never sees language.
---
# i18n-first (English + Spanish)

## Rules
- No user-facing literal in TSX, TS or Rust. Use t('key') in the UI and LocKey ids in content and simulation.
- Every change updates loc/en.json AND loc/es.json, and reads naturally in the en-XA pseudo-locale.
- Placeholders, plural categories and ICU structure must match across locales. No string concatenation.
- Numbers, dates, currency and lists: Intl only (tabular mono in tables). Never format in the worker.
- Spanish: neutral international Spanish; tú for direct actions, third person for world narration; "Redline" is not translated.
- Keys are stable and descriptive: area.subject.detail (hud.debtService, event.iraq.choice.invade).

## Steps
1. Add the key to en.json and es.json in the same edit; check placeholder parity.
2. For plurals use ICU: "{count, plural, one {# día} other {# días}}".
3. Use it through t(key, vars) in the UI; in content TOML use label = "loc:...".
4. Run cargo run -p redline-tools -- i18n check, npm run test --workspace web, npm run e2e --workspace web (en, es, en-XA).
5. Confirm the same seed + command log hashes identically with the UI set to en and to es.

## Done when
- i18n check passes: no missing, extra or mismatched keys in any locale;
- e2e screenshots show no overflow or truncation in es and en-XA;
- No bare user-facing string was introduced.
