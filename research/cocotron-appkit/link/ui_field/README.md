# Single-line text fields

Run the [routing check](../ui_routing/README.md) with `--field` and a fresh
output directory. This includes the items, layering and earlier groups.

Adds 13 strong names from Ghostty ordinal 22: `TextField` (the
`LocalizedStringKey` initializer with `onEditingChanged` and `onCommit`, its
nominal type descriptor and View conformance), `PlainTextFieldStyle` (the
initializer, metadata accessor, nominal type descriptor and
`TextFieldStyle` conformance), and the `textFieldStyle(_:)`,
`onSubmit(of:_:)` and `focusable(_:)` modifiers with their opaque type
descriptors. Coverage rises from 561 to 574 of 654 strong names.

The separate Swift 6 consumer binds all 13 names. It stores a
`TextField<Text>`, so it also calls the metadata accessor
`TextFieldVMa`. The check requires that name to lie outside Ghostty's imports and
exports it. No field code is inlinable, so nothing else is emitted into
clients. The fixup counts are printed rather than pinned until the first
ARM64 replay.

`input.patch` gives `FocusState.Binding` an internal identity and lets the
keyboard session hold one editing session. The check applies it to copies
of `Environment.swift` and `Keyboard.swift`; neither public interface
changes. Each build patches fresh copies of the unpatched originals, because
the source list is shared between builds and a second patch would reverse
the first. `tests/test_field_inputs.py` runs the step twice and checks both
copies are patched forward and the originals are untouched.

The Linux client checks:

- An empty field shows its title as placeholder text in a quarter of the
  primary color. A non-empty field shows its value.
- Typing edits the binding through the shared editor. Editing begins with the
  first change (`onEditingChanged(true)`), and the session survives remounts
  while the same focus binding holds focus.
- Return and Shift-Return do not insert a newline. They end the session,
  then run `onCommit` and the `onSubmit` actions whose triggers include
  `.text`, innermost first. Command-Return is not handled.
- Focus moving to another field, or `resignFocus`, ends the session.
- `focusable(false)` keeps a field visible but stops its input. The innermost
  setting wins.
- The default bezel insets the text by 4 and 2 points inside a 1 point edge.
  The edge is a quarter of the primary color. The fill is white in light mode
  and 12% white in dark mode, both checked in pixels. `PlainTextFieldStyle`
  draws the text alone. A custom style receives the configuration, and the
  innermost style wins.

Four mutations each fail at their own test: Return inserting text, editing
beginning on every change, ignoring `focusable(false)`, and outer-first
submit order. These tests do not cover caret painting, IME composition,
selection drawing, Tab focus traversal or native text services.
