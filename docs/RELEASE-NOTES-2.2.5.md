<!-- Made by Nordan -->
# WindowCraft 2.2.5

If Windows 11 still shows the new right-click menu, apply the classic menu tweak again. WindowCraft now sets both registry values that control the menu.

Time Machine keeps the original values when you apply a tweak more than once. Rolling back an older session also undoes later changes to the same tweak. Other tweaks in those later sessions stay in place. To keep the earlier settings, roll back only the latest session.

- WinUtil imports now recognize `WPFTweaksDisableLockscreen`. Both the app and the CLI list unknown tweaks and apps they skipped.
- The services tweak leaves MapsBroker disabled if it was already off.
- OpenCode uses the WinGet ID `Anomaly.OpenCode`. The catalog links to the new BlurAutoClicker site and includes Nilesoft Shell and SyncTrayzor in the open-source filter.
- The system repair description shows the order in which the checks run. CHKDSK runs first, followed by DISM and SFC.
