<!-- Made by Nordan -->
# WindowCraft 2.3.0

WindowCraft now opens directly on Applications by default. The first-run questions are gone. You can dismiss page tips and bring them back in Settings.

## Tweaks and cleanup

Point to a status dot to see how many settings match. Green means applied, amber means partly applied, gray means unavailable and red means WindowCraft could not read the current value.

Disk Cleanup and the component base reset are separate choices. Neither runs in the Standard preset. Standard still clears temporary files. WindowCraft warns you when it cannot restore deleted files.

Resetting the component base removes older component versions. You can no longer uninstall updates already present. WindowCraft leaves the restart to you and keeps more of the DISM error message if the operation fails.

## Applications and repairs

WindowCraft retries a Battle.net installation with an explicit location if WinGet asks for one. It also recognizes Chocolatey results that require a restart.

Windows Update repair preserves services that were already stopped. Network reset tries both protocols and reports the first failure if either command fails.

## File converter

Choose files first. The format picker groups compatible outputs by type and shows only formats available for every selected file. The converter saves a copy next to the original.

File converter 1.1.0 can trace pictures into SVG paths, save pictures as PDFs and export PDF pages as images. TXT extracts text already present in a PDF. Scanned pages need OCR. SVG tracing works best on logos and illustrations.

The extension catalog no longer lists the YouTube downloader.

## ISO Studio

New Lite recipes disable Recall and keep its component files. Imported recipes retain their settings. The build plan lists component cleanup even when the recipe keeps the current component base.

ISO Studio checks that the bundled WindowCraft executable can run on the target architecture. If mounting fails, the log includes the error code, architecture and build details.
