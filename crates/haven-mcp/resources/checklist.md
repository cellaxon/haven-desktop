# Haven Desktop screen checklist

Use with the `fake` backend unless a step says otherwise. For each screen: look with `screenshot`
(scale 0.6–0.75 for overviews, 1.0 to read small text), find ids with `snapshot {"text": false}`.

## What to look for on every screen

- Text cut off, overlapping, or running outside its box; buttons touching each other or the dialog
  close button.
- Mixed languages (English CLI text on a Korean screen and the other way round), missing
  translations, inconsistent wording for the same action.
- Alignment and spacing that differs from neighbouring screens (headers, counts next to titles,
  field labels above inputs, empty states).
- Colors: status dots and red buttons readable on the background; selected rows and sidebar item
  visible in both themes.
- Empty, loading and error states say what happened and what to do.
- Narrow window (`resize` 998x800): nothing disappears without a way to reach it.

## Screens

1. Containers: table, grouping on/off, search, sort, details panel (info, logs, usage tabs, more
   menu), run dialog (basic and advanced), prune confirmation (cancel), Compose window
   (`file_dialog {"paths": ["compose/compose.yaml"]}`, then `compose-open`).
2. Images: pull bar and engine picker, table (untagged rows), build, tag, remove confirmation
   (cancel), check for updates, more menu (import, load, registry login — cancel).
3. Volumes and networks: create dialogs (engine picker, labels), remove confirmation (cancel),
   network connections dialog.
4. Ports, Activity, File transfers: lists and empty states, filters, search.
5. Usage: session disk, disk contents, session resources (do not save).
6. Settings: every tree node; theme menu (sidebar and Settings > General: swatches, check mark,
   follow system) and language; terminal preview.
7. Files window (`detail-files`, then `windows`): both panes, path bar, name clash dialog.

## Matrix

Run the pass in `ko` + light, then `en` + dark (`launch` with `lang`, `set_theme`), then once more
at 998x800. Spot-check one light and one dark open-source theme (`set_theme` with a theme name, such
as `solarized-light` or `dracula`).

## Report

Group findings by severity (broken, misleading, inconsistent, polish). For each: screen, language
and theme, steps as MCP calls, expected vs actual, screenshot file name.
