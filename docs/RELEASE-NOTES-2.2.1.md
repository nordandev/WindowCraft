<!-- Made by Nordan -->
# WindowCraft 2.2.1

Time Machine now lets you close the Configuration Drift banner, the Active control on Windows Updates matches the Apply buttons, the warning icon is redrawn, and grouped card dividers are inset evenly on both sides.

## Configuration drift in Time Machine

Time Machine now shows the same Configuration Drift banner as every other page, with the X button. Before, the shared banner was hidden on Time Machine and the page showed its own copy without an X.

Closing the banner with X also hides the amber count next to Time Machine in the sidebar. WindowCraft keeps the dismissal in `settings.json` under `drift_check_state.dismissed`. It survives a restart and lasts until the set of reset tweaks changes. Closing the banner does not re-apply or change any Windows setting.

The Configuration Drift list in Time Machine stays visible after the banner is closed. Its group header gets a small Re-apply button so you can still repair the tweaks by hand.

## Windows Updates controls

On the Windows Updates page, the mode in use now shows a green "Active" control that cannot be clicked. It has the same 32 px height, 8 px corner rounding and width as the Apply buttons of the other modes. Before, it was a 28 px tinted pill badge.

All buttons in that column share one width. WindowCraft measures it from the longer of the Apply and Active labels in the current language.

## Warning icon and dividers

The warning icon (the exclamation mark in a triangle) is redrawn with a rounded triangle, a thicker stroke and a filled circle for the dot. In banners, it is drawn at 18 px inside the 28 px tinted circle and lifted 1 px so it looks centred. Other banner icons stay at 15 px.

Dividers between rows in grouped cards are now inset 14 px on both sides. In 2.2.0 they were inset 48 px on the left and 14 px on the right.

No interface strings were added, and translations are unchanged. The user guide page `docs/guide/time-machine.md` is updated for the new drift banner behaviour.

## Tested

`cargo test --release --locked` passed: 674 tests, with 42 opt-in tests ignored. The changed views were rendered with Iced on test data and checked.

No VM test pass ran for 2.2.1, and nothing was tried by hand on a live system. Not checked: the high-contrast theme and the light theme for the new Active control, and the redrawn warning icon at 150% and 200% scaling.
