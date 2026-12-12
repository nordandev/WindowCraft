<!-- Made by Nordan -->
# WindowCraft 2.2.0

A short startup intro plays when the window opens, the sidebar folds to a rail of icons, and the pages and controls are redrawn as floating panels and cards.

## Startup intro

Opening WindowCraft plays a 4.6 s animation with no sound. An accent bar slides in from the right, hops and grows into the app tile, and a small window glyph lands on it to open the iguana artwork. The "WindowCraft" wordmark then slides out from behind the tile before the scene fades into the window.

Any mouse click or key press skips the intro at once. It does not play when Windows animations are turned off, when WindowCraft starts with `--open`, `--inspect`, `--preset` or `--config`, or when the hidden `--no-intro` flag is passed. Restarting as administrator passes `--no-intro` so the intro plays once.

Settings has a switch for it, "Intro at start", at the bottom of the "Introduction and tips" group. It is on by default and saved in `settings.json` under `intro`.

## Floating sidebar

The sidebar is now a floating panel with 14 px rounded corners and an 8 px margin from the window edge. It is 252 px wide when open (up from 220 px) and folds on a spring to a 76 px icon rail. The folded state is saved in `settings.json` under `sidebar.collapsed`. While the sidebar opens, the labels resolve from scrambled characters to text from left to right. In the rail, hovering an icon shows its name in a tooltip on the right, and pending counts on Applications and Time Machine appear as small dots on the icons.

Search moved from the page toolbar into the sidebar, with a `Ctrl K` hint on the right. Pressing Ctrl+K or Ctrl+F, or clicking the search icon in the rail, opens a folded sidebar and puts the cursor in the search field.

Pages sit in two groups: "Modules" (Applications, Tweaks & Privacy, System Config & Fixes, Windows Updates, ISO Studio) and "Tools" (Time Machine, System & Gaming Inspector, Extensions). The sidebar footer holds only the Settings button and a light/dark switch with a redrawn sun icon. Following the Windows theme stays a choice in Settings under General, Theme. The Administrator or Standard user badge moved from the sidebar to the right side of the page header, and the Windows build line is no longer shown in the sidebar. The version number moved out of the sidebar footer to a "Version" row at the top of Settings, About.

## Pages and controls

Each page sits in its own floating panel with 14 px rounded corners and a 64 px header bar at the top. The header shows the sidebar group name, a slash and the page title on the left (Settings shows only its own title) and the Administrator or Standard user badge on the right. The X-Ray Inspector drawer is a floating panel with the same 14 px corners and 8 px gap. The bottom action bar floats across the full width of the page panel instead of a fixed 560 px box.

Grouped rows sit in cards with 12 px rounded corners (up from 9 px) and 1 px dividers inset 48 px from the left and 14 px from the right. Control corner rounding went from 6 px to 8 px, and section headings from 12 px to 13 px. Banners are cards with a 28 px tinted circle behind their icon. Empty lists in Time Machine, System & Gaming Inspector (Interrupts and Autoruns), Extensions and search results show a 48 px circle with an icon and one centred sentence.

Checkboxes and switches use custom animated widgets. Toggling a 16 by 16 px checkbox eases the accent fill and check mark in or out over 160 ms. Toggling a 36 by 20 px switch slides the knob over 200 ms and crossfades the track; holding the pointer down on the switch stretches the 16 px knob to 20 px toward the middle over 120 ms, and dragging outside before release cancels the toggle. Both controls switch at once under reduced motion.

Pressing a button or row eases in over 120 ms and eases back out over 240 ms. Standalone controls narrower than 180 px shrink to 97% scale while pressed. Rows in a grouped list stay at full size and deepen their hover tint to twice the hover opacity when pressed.

Primary buttons have a light vertical gradient on their fill and keep semibold text, while secondary, destructive and quiet buttons use regular weight. Destructive buttons have a light red tint and border. On the Tweaks & Privacy toolbar, Minimal, Standard and Advanced are joined into one button group, and Detect Applied, Clear, Import and Export use borderless quiet buttons with icons. Category filters on Applications are 26 px pill chips, and badges are tinted pills (outlined in high contrast), while the role badge in the page header keeps its bordered monospace style. On Tweaks & Privacy, detectable tweaks show "Applied" in green or "Partly applied" in amber when detected and nothing when untouched, in place of the old status dots.

The 10 new interface strings are translated into all 8 languages (English, Polish, German, French, Spanish, Italian, Brazilian Portuguese and Ukrainian).

## Tested

No VM test pass ran for 2.2.0. Every page was checked from rendered screenshots in the dark and light themes, and the owner inspected the running app.

Not tested: the high-contrast theme, reduced motion and keyboard focus on the new sidebar were not checked by eye.
