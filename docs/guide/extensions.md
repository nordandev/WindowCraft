<!-- Made by Nordan -->

# Extensions

Use Extensions to install and run optional tools from the WindowCraftExtensions GitHub repository. Opening the page checks `%LocalAppData%\WindowCraft\extensions` for installed tools. WindowCraft checks the folder again after an installation, update or removal.

You can keep typing or choosing a folder during the check. Buttons that install, update, uninstall or run a tool stay disabled until the list is current. To download the catalog, click Get list.

## Page controls

### Get list / Refresh

Downloads `index.json` from the WindowCraftExtensions GitHub repository and lists every extension that is not installed yet. Click Get list to see what is available for the first time, or Refresh to check for new extensions and updates. WindowCraft tries `api.github.com` first and falls back to `raw.githubusercontent.com`. Nothing is fetched or installed until you click this button.

Changes: None.

### Install

Installs an extension by downloading the build for your processor (x64 or arm64) and checking its SHA-256 hash against the index. Click Install next to an extension in the list to add it to WindowCraft. Failed downloads retry up to 4 times. When WindowCraft runs as administrator, it locks `extensions` to `Administrators` and `SYSTEM`. It then writes the executable and its `extension.json` manifest into `extensions\<id>` in the data folder.

Changes: Creates `extensions\<id>\<entry>` and `extension.json` in the data folder.

Undo: Click Uninstall.

Note: When WindowCraft runs elevated, an extension only runs if `extensions`, its folder, and its executable remain locked to `Administrators` and `SYSTEM`.

### Update

WindowCraft checks that the newer version matches your app version and processor architecture. It downloads the executable to `<id>.download` and verifies its SHA-256 hash before moving the installed version to `<id>.previous`. The extension's `data` folder moves to the new version.

WindowCraft checks for an interrupted update when it reads the list of installed extensions. If the replacement failed, it can restore the previous folder. If both versions have data, WindowCraft keeps both folders and hides the extension from the installed list. Choosing Install again reports the conflict. Check the contents of both folders before removing either one.

Uninstall removes the extension and its data. It does not roll back an update.

### Uninstall

Deletes an installed extension and any files stored in its folder. Click Uninstall when you no longer want an extension or want to reclaim disk space used by its `data` subfolder.

Changes: Removes `extensions\<id>` and its `data` subfolder from the data folder.

Undo: Click Get list and Install again.

## Metadata stripper

Extension id `metadata-stripper` (version 1.0.1, MIT license, requires WindowCraft 1.5.0 or newer). Runs `metadata-stripper.exe --json --lang <tag> -- <files...>` locally with no network access.

### Remove metadata from files

Creates clean copies of photos, audio, and video files with personal metadata removed. Use it before sharing files when you want to strip GPS coordinates, camera tags, dates, author details, comments, editing history, thumbnails, or embedded cover art. Clicking Choose files opens the Choose files to clean picker (Photos, audio and video). Each clean copy is saved beside the original with `-clean` added to the file stem, or `-clean-2` if that name is taken. JPEG files keep their color profile, Adobe color transform, and EXIF orientation tag.

Accepted input patterns: `*.jpg;*.jpeg;*.jfif;*.png;*.webp;*.gif;*.mp3;*.aac;*.flac;*.mp4;*.m4a;*.m4v;*.m4b;*.mov;*.3gp;*.mkv;*.mka;*.webm;*.avi;*.wav;*.aif;*.aiff;*.ogg;*.oga;*.opus;*.wma;*.wmv;*.asf`.

Changes: Creates `<name>-clean.<ext>` next to each chosen file. The original file stays unchanged.

Undo: Delete the `-clean` output file.

Note: FLV, OGV, TS, and HEIF files are not supported.

## File converter

Click Choose files, select one or more files, then choose a category and click an output format to start. The grid shows formats shared by all selected files. If you select a PDF and an MP3 together, pick them separately. Each file keeps its original name and contents. A copy goes into the same folder, with a suffix such as ` (2)` if the name is taken.

If SVG or PDF is missing, click Refresh and update File converter to [1.1.0](https://github.com/nordandev/WindowCraftExtensions/releases/tag/file-converter-v1.1.0) or later. Try a single PNG or JPG. Choose Images for SVG or Documents for PDF. The picker hides any format already present in your selection.

All conversion runs on this computer. The command line is `file-converter.exe --json --lang <tag> --to <format> -- <files...>`.

### Images and documents

| Input | Output |
| --- | --- |
| PNG, JPG, JPEG, JFIF, WebP, GIF, BMP, TIF, TIFF, ICO, CUR, TGA, QOI, PPM, PGM, PBM, PNM, PAM, HDR, EXR, DDS or FF | PNG, JPG, WebP, AVIF, BMP, TIFF, GIF, ICO, CUR, QOI, TGA, DDS, PPM, PGM, PBM, PAM, HDR, EXR, FF, SVG or PDF |
| SVG | PNG, JPG, WebP, AVIF, BMP, TIFF, GIF, ICO, CUR, QOI, TGA, DDS, PPM, PGM, PBM, PAM, HDR, EXR, FF or PDF |
| PDF | PNG, JPG, WebP, AVIF, BMP, TIFF, GIF, ICO, CUR, QOI, TGA, DDS, PPM, PGM, PBM, PAM, HDR, EXR, FF or TXT |
| Markdown | HTML or TXT |
| TXT | HTML |

PDF export creates a single page for each picture. A multi-page PDF becomes a new folder of numbered images. TXT extracts embedded text from PDFs. Scanned pages need OCR, which the converter does not perform.

SVG export traces shapes as vector paths. It works best for logos and illustrations. Photos, gradients and partial transparency can lose detail. The converter traces up to 1,536 pixels per side and keeps the original canvas size. SVG files have a 16 MiB limit. SVG input renders at its declared size without loading linked files.

JPG and PDF place transparent pixels on white. WebP is lossless. ICO and CUR fit within 256 pixels per side. The cursor hotspot is at the top left. The converter reads the first frame of an animated GIF for still formats and refuses to discard frames for WebP. DDS supports single textures.

### Audio and video

| Input | Output |
| --- | --- |
| MP3, FLAC, WAV, AIF, AIFF, M4A, AAC, OGG, OGA, CAF, MKA or a supported audio track in a video | MP3, WAV, FLAC, AIFF, AU or CAF |
| MP4, M4V, MOV, M4A, MKV, MKA, WebM or 3GP with AAC or ALAC | M4A |
| WebM, MKV, MKA, MP4, M4A or MOV with an Opus track | Opus |
| MP4, M4V, MOV, MKV, WebM or 3GP | MP4, MOV, MKV or WebM |

Choosing WAV for an MP3 decodes the sound into uncompressed audio. It cannot restore information lost during MP3 compression. MP3 encoding uses LAME at V0 and folds surround sound to stereo. FLAC keeps up to 24 bits.

Video, M4A and Opus copy compatible streams without re-encoding. A filename alone cannot identify the codecs inside. An incompatible track can prevent conversion. WebM output omits subtitles.

### Data

JSON, JSONL, NDJSON, YAML, YML, TOML, CSV and TSV can be saved as JSON, JSONL or YAML. For TOML output, use a JSON or YAML object without null values. CSV and TSV need a list of flat records with unique column names. Table input keeps each field as text. JSONL writes one record per line.
