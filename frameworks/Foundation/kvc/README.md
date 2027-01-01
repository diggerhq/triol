# N06 Foundation: KVC, KVO, predicates, attributed strings and formatting

Original C11 for the Foundation pieces ticket N06 owns. The core is written
against two consumed interfaces, declared in `include/tk_rt.h`: the objc runtime
(selectors, classes, method lookup, class pairs, ivars) and N02's value classes
(NSNumber, NSString, NSArray, NSNull). Neither is on main yet, so
`tests/stub_rt.c` stands in for both in tests only.

| Part | File | Covers |
|---|---|---|
| KVC | `src/kvc.c` | `valueForKey:`/`setValue:forKey:` and key paths; accessor search `get<Key>`, `<key>`, `is<Key>`, `_get<Key>`, `_<key>`, then ivars `_<key>`, `_is<Key>`, `<key>`, `is<Key>` under `accessInstanceVariablesDirectly`; scalar boxing; `valueForUndefinedKey:`, `setNilValueForKey:`; collection operators `@count @sum @avg @max @min @unionOfObjects @distinctUnionOfObjects @unionOfArrays @distinctUnionOfArrays` |
| KVO | `src/kvo.c` | isa swizzling to runtime-made `NSKVONotifying_<Class>` with overridden `class` and notifying setters; key-path chains rewired on intermediate changes; options NEW, OLD, INITIAL, PRIOR; manual `will`/`didChangeValueForKey:`; `automaticallyNotifiesObserversFor<Key>`; removal of an unregistered observer raises `NSRangeException` |
| NSPredicate, NSExpression | `src/predicate.c` | recursive-descent parser, `predicateFormat` canonical form, `%@ %K %d %f` arguments, `$variables`, comparison and string operators with `[c]`/`[d]` (Latin-1 folding), `IN`, `BETWEEN`, `ANY/ALL/NONE`, arithmetic, `filteredArrayUsingPredicate:` |
| NSAttributedString | `src/attrstr.c` | UTF-16 lengths, maximal coalesced attribute runs, set/add/remove/replace, `attribute:atIndex:longestEffectiveRange:inRange:`, enumeration |
| NSLocale, NSCalendar, NSNumberFormatter, NSDateFormatter | `src/fmt_icu.c` | ICU C API; dates are seconds since 2001; gregorian calendar only |

Unimplemented entry points call `tk_unsupported(what)`, which the runtime turns
into `T0 UNSUPPORTED <launch> <what>`: `kvc_value_type` (struct and pointer
ivars), `kvc_unbox_object`, `kvc_operator_non_array`, `kvo_observe_array`,
`kvo_setter_type`, `nspredicate_function` (`SUBQUERY`, `FUNCTION`),
`nspredicate_matches` (needs ICU regex), `nspredicate_long_string`,
`nsexpression_fractional_power`, `nslocale_key`, `nsnumberformatter_style`,
`nscalendar_identifier` (non-gregorian).

## Check

```sh
frameworks/Foundation/kvc/check.sh
```

Needs clang and ICU found by `pkg-config icu-i18n`. It builds both tests with
ASan and UBSan, compares them with the pinned transcripts in `vectors/`, builds
each negative-control mutant and requires its test to fail, and syntax-checks
the core for `arm64-apple-macos13`.

| Mutant | Breaks | Caught by |
|---|---|---|
| `TK_MUTANT_DOUBLE_NOTIFY` | KVO delivers each change twice | the per-change notification counts |
| `TK_MUTANT_UNSHARED_DEPS` | each key-path chain gets its own dependency observer, so a shared change notifies twice | `fullName notifications: o1=1 o2=1` |
| `TK_MUTANT_NO_COALESCE` | equal adjacent attribute runs stay split | run counts |
| `TK_MUTANT_UNIX_EPOCH` | dates counted from 1970 instead of 2001 | every date and calendar check |

Formatting expectations in `tests/test_fmt.c` are hand-written from public CLDR
data and Apple's documentation for en_US, de_DE and fr_FR. They were not
captured on a Mac.

## Known deviations

- Not provided yet: `mutableArrayValueForKey:` and KVO's to-many change kinds (insertion, removal, replacement).

- `@sum` and `@avg` return an integer or double NSNumber; Apple returns NSDecimalNumber.
- Exception reasons omit the object address Apple prints.
