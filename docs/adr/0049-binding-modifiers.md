# ADR-0049: Binding modifiers and hide when empty

- Status: proposed
- Date: 2026-12-14

## Context
`{{column}}` inserted the raw value (issue #213). An empty address line left a blank line, a
number could not be padded or rounded, and an empty value had no fallback. Every merge with
optional columns hit this. Only the date bindings had a format, `{{now:%d.%m.%Y}}` (ADR-0015).

The repo parsed `{{…}}` in five places that had to agree by hand: `commands::collect_names`
and `interpolate`, `collect_bindings` of `doc.check`, `text::substitute` of the renderer, the
studio's `bound_column`, and one reader in each phone shell. The values of a label are a map
keyed by the binding as written, so `now+1d:%Y` is a key, and a column may be called
`Price: EUR` or `a|b`.

The syntax is permanent once files use it. Rejected: printf formats as in gLabels
(`%08.2f`): a second format language beside strftime, and most of it has no use on a label.
Rejected: expressions, conditions or a filter pipeline (`{{a|replace:x:y|trim}}`); that is
scripting, and an order-dependent pipeline cannot be extended without breaking files.
Rejected: removing every blank line of a text; a blank line can be intended. Rejected: a
`title` case; it is wrong for many names and languages.

## Decision
- **One grammar.** A binding is `{{name[:format][|modifier]…}}`, parsed by
  `labely_core::binding::Binding::parse`. The `:format` slot is what the date bindings already
  use: strftime for `now…`, a number format for every other name.
- **Number format.** `0W` pads with zeros to `W` characters (at most 64), `.D` rounds to `D`
  decimals (at most 12), `0W.D` does both: `{{qty:05}}`, `{{price:.2}}`. The value is rounded
  on its digits, half away from zero, without floating point. A value that is not a plain
  decimal number (`A12`, `1,5`, `1e3`) passes through unchanged. A width without the leading
  `0` is an error, so it stays free for a later meaning.
- **Four modifiers.** `default=text` is used when the value is empty, `upper` and `lower` set
  the case, `skipline` drops the line of the text the binding stands in when the value is
  empty. Empty means nothing but white space. They are flags, not a pipeline: each can be given
  once, in any order, and they always apply as default, then format, then case.
- **`skipline`.** A line of a text goes, with its line break, when it holds `skipline`
  bindings and all of them are empty (`binding::line_mask`). Other text on the line does not
  keep it, so `Tel: {{phone|skipline}}` goes as a whole. With rich-text spans the mask is
  taken on the text as written, so the spans keep their places (`span_runs` in
  `crates/render/src/lib.rs`).
- **Dates.** A date binding keeps its whole format, which may hold `:` and `|`. Only known
  modifiers at its end are taken off: `{{now:%b %Y|upper}}`. Its value is stored under the
  text without them (`commands::binding_values_at`).
- **Names as written win.** A binding that is a value as written is that value, before any
  parsing. Existing documents with a column `Price: EUR` or `a|b` print as before; such a
  name cannot take modifiers.
- **Failing visibly.** An unknown name stays on the label as written, with or without
  modifiers, and so does a binding whose modifiers do not parse. Unknown is not empty:
  `default`, `skipline` and `hide_when_empty` do not act on it.
- **`Element.hide_when_empty`.** An element with the flag is left out of a label on which
  every binding of its text, code data, image asset or table cells is empty, after `default`
  (`binding::hides_element`). An element without bindings is never hidden by it. It is a frame
  key of `element.set_props`, optional and left out of the file when false, and a mirror copy
  follows its source. The renderer, `doc.check`'s code round-trip and the testkit's fake
  renderer apply it.
- **One parser.** `commands::interpolate`, `bound_names`, `doc.check` and the renderer's
  `text::substitute` call `labely_core::binding`. The studio's `bound_column` and `is_bound`
  use `binding::key`. The phone shells keep a small reader of their own for "which column is
  this element bound to" (`bindingKey` in `EditorLogic.kt`, `Bindings.key` in
  `EditorData.swift`), which cuts the name at the first `:` or `|`; they render through the
  engine. The NiimBlue converters only write plain `{{column}}` and `{{now…:format}}`, which
  parse as before.
- **Check.** `doc.check` reports `binding_invalid` (error) for an unknown modifier or a bad
  number format on a known name; with an unknown name it stays `binding_missing`. It does not
  report `binding_empty` when the binding has `default` or `skipline`, or the element has
  `hide_when_empty`.
- **Frontends.** The studio's inspector has a "Hide when empty" switch under "Hidden" for
  elements that can hold a binding. The Android arrange sheet has it as an action under the
  lock and hide actions, the iOS arrange sheet as a switch row. The modifiers are typed into
  the text; no frontend has a picker for them. MCP and the CLI get both through the registry.

## Consequences
- The command schemas changed (`hide_when_empty` on the element in `doc.get` and the element
  outputs). `API_VERSION` stays 3: there is no release tag yet, and the hash pinned in
  `crates/core/tests/it/schema.rs` is updated. `FORMAT_VERSION` stays 2. A Labely from before
  this change refuses a file that has `hide_when_empty` with a parse error for an unknown
  field.
- Two documents change meaning. A date format that ends in a literal `|upper`, `|lower`,
  `|skipline` or `|default=…` now takes it as a modifier. A binding such as `{{qty:05}}` on a
  known name printed as literal text with a `binding_missing` warning and is now formatted.
  Both are *unverified* against real files; none is known.
- Decimal commas and thousands separators are not read; such values pass through unchanged.
- No render golden changed.
- In the editors an element with `hide_when_empty` disappears from the canvas while the
  shown record leaves it empty. It stays in the layer list and can be selected there.
- The mobile switch is not in `design/labely-mobile.figcraft`; it reuses the sheet's action
  and switch-row styles. *Unverified* on a phone: the mobile sheets ran only in unit tests on
  the host.
- Not done here: fitting text to a length (#214), an operator mode (#222) and more serial
  formats (#223).
