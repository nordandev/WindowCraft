<!-- Made by Nordan -->
# WindowCraft accessibility

WindowCraft runs on Windows 11 on x64 and ARM64. Our goal is for people to review and apply changes using the keyboard and their preferred Windows accessibility settings.

## Keyboard navigation

- Press `Ctrl+K` or `Ctrl+F` in the main window to focus search. This also expands the sidebar if it is collapsed.
- Use `Tab` and `Shift+Tab` to move between controls that accept keyboard focus.
- Focus an app row or a switch and press `Enter` or `Space` to change it.
- When you close the window with pending selections, press `Esc` to keep working. `Tab` and `Shift+Tab` move between the two answers.
- Press `Esc` to dismiss a confirmation or a tip. When the search box has focus, the first `Esc` leaves the box. Press `Esc` again to clear the query. If the inspector is still open, another `Esc` closes it.

## Contrast and motion

WindowCraft uses its own high-contrast colors when a Windows contrast theme is active. These colors take precedence over the Light and Dark options in [Settings](docs/guide/settings.md).

Turning off animation effects in Windows disables smooth scrolling in WindowCraft and makes checkboxes and switches change state immediately.

## Known limitations

If the focused control is outside the visible area, you may need to scroll to see it. We have not tested WindowCraft with Windows Narrator.

## Report an accessibility barrier

[Open a GitHub issue](https://github.com/nordandev/WindowCraft/issues/new). Name the page or control and describe what you tried to do and where you got stuck. Include your WindowCraft version and Windows build. If you use assistive software, include its name and version if you know them.

A text description is enough. Leave personal information out of public reports.
