<!-- Made by Nordan -->
# WindowCraft 2.1.0

Controls, contrast, keyboard focus and banners are reworked across the window, and switching pages starts at the top again.

## Controls and contrast

Buttons, chips, tab bars and drop-downs are 32 px high with 13 px text. Before, controls used a mix of sizes and mostly 12 px text. List rows are 48 px high, up from 42 px. On the Extensions page, buttons are 28 px high with 12 px text, except when a button sits next to a link field or a drop-down, where it stays 32 px high to match it.

Primary buttons use a deeper blue fill (`#0A6FE0` in the dark theme, `#0068D6` in the light theme) so white text reaches the WCAG AA contrast ratio. In the light theme, the accent is `#0068D6`, tertiary text is `#686B72`, and green is `#1F7A35`. A disabled button now fades as a whole, with a lighter fill, grey text and a faint border, instead of only greying the text.

## Keyboard focus

Tab and Shift+Tab move focus between buttons and clickable rows. Enter or Space presses the focused control. A 2 px ring in the accent colour shows where the focus is.

Two limits remain in this release: focus can reach controls behind an open dialog, and a focused item outside the visible area is not scrolled into view.

## Banners and scrolling

The Configuration Drift banner ("tweaks reset since they were applied") now has an X button. Closing it hides the banner until the set of reset tweaks changes. WindowCraft keeps a fingerprint of that set in `settings.json` under `drift_check_state.dismissed`. Job result notices and the new-version banner also close with the X button; their "Dismiss" text button is gone. The Time Machine banner has no X.

Changing the page or a tab now starts at the top. Before, a page could open scrolled 100 to 170 px down when no banner was shown.

## Other changes

- Group dividers run from edge to edge of the list instead of starting after an inset.
- Badges (Active, FOSS, USB, Standard user and others) have a fixed 20 px height with centred text. On Windows Updates, the Active badge is 28 px high and sits on the same axis as the Apply buttons.
- On the first-start questions and the ISO Studio mode cards, the number key is a centred 26 px square filled with the accent colour when selected, and the cards have more padding.
- Internal, with no visible change: `update()` in `app.rs` and `views.rs` are split into one module per page (`app/*.rs`, `views/*.rs`). The ISO crate dropped two unused fields from the Microsoft download answer and an `expect()` call.

## Tested

WindowCraft 2.1.0 was built on the development PC, and every page was checked from screenshots.

Not tested: nothing was run in the VM, nothing that changes the system was run for this release, keyboard focus was not tried with Narrator, and the light and high-contrast themes were not checked by eye.
