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

Extension id `file-converter` (version 1.0.0, MIT AND LGPL-2.0-or-later license, requires WindowCraft 1.5.1 or newer). Runs `file-converter.exe --json --lang <tag> --to <target> -- <files...>` locally with no network access and no bundled `ffmpeg`.

### Convert files

Converts images, audio, video containers, data files, or Markdown into the format chosen in Convert to. Pick a target format and click Choose files when you want to convert files on your own PC. The Choose files to convert picker filters to files accepted by the selected target format. Each output file is saved next to the original as `<name>.<ext>`, or `<name> (2).<ext>` if that name is taken. Files already in the target format are skipped.

Changes: Creates the converted file beside each input file. The original file stays unchanged.

Undo: Delete the converted output file.

Inputs: `*.png;*.jpg;*.jpeg;*.jfif;*.webp;*.gif;*.bmp;*.tif;*.tiff;*.ico;*.tga;*.qoi;*.ppm;*.pgm;*.pbm;*.pnm;*.hdr;*.exr;*.dds;*.ff`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| PNG image | `png` | Converts raster images to PNG. Animated GIF inputs use their first frame. |
| JPG image | `jpg` | Converts raster images to JPEG. Transparent pixels become white. Animated GIF inputs use their first frame. |
| WebP image (lossless) | `webp` | Converts raster images to lossless WebP. Refuses animated GIF inputs so frames are not lost. |
| AVIF image | `avif` | Encodes raster images as AVIF at quality 80. Animated GIF inputs use their first frame. |
| BMP image | `bmp` | Converts raster images to uncompressed BMP. Animated GIF inputs use their first frame. |
| TIFF image | `tiff` | Converts raster images to TIFF (saved with `.tif` extension). Animated GIF inputs use their first frame. |
| GIF image | `gif` | Converts still raster images to GIF. Refuses animated GIF inputs. |
| ICO icon | `ico` | Converts raster images to Windows ICO icons of at most 256 px per side. Animated GIF inputs use their first frame. |
| QOI image | `qoi` | Converts raster images to Quite OK Image (QOI) format. Animated GIF inputs use their first frame. |

Inputs: `*.mp3;*.flac;*.wav;*.aif;*.aiff;*.m4a;*.aac;*.ogg;*.oga;*.caf;*.mka;*.mp4;*.m4v;*.mov;*.mkv;*.webm;*.3gp`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| MP3 audio | `mp3` | Decodes audio tracks from audio or video files and encodes MP3 with LAME at VBR V0. Surround sound is folded to stereo, and the file gets a seekable VBR header. |
| FLAC audio | `flac` | Decodes audio tracks from audio or video files and encodes lossless FLAC. A 24-bit source stays 24-bit. |
| WAV audio | `wav` | Decodes audio tracks from audio or video files into uncompressed WAV. |
| AIFF audio | `aiff` | Decodes audio tracks from audio or video files into uncompressed AIFF. |

Inputs: `*.mp4;*.m4v;*.mov;*.m4a;*.mkv;*.mka;*.webm;*.3gp`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| M4A audio | `m4a` | Remuxes the first compatible AAC or ALAC audio track into an M4A container without re-encoding. Refuses inputs without an AAC or ALAC track. |

Inputs: `*.webm;*.mkv;*.mka;*.mp4;*.m4a;*.mov`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| Opus audio | `opus` | Remuxes the first Opus audio track into an Ogg/Opus container without re-encoding. Refuses inputs without an Opus track. |

Inputs: `*.mp4;*.m4v;*.mov;*.mkv;*.webm;*.3gp`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| MP4 video | `mp4` | Remuxes video and audio streams into an MP4 container without re-encoding. Refuses inputs with incompatible codecs (like Vorbis audio). |
| MOV video | `mov` | Remuxes video and audio streams into a MOV container without re-encoding. Refuses inputs with incompatible codecs (like VP9 video). |
| MKV video | `mkv` | Remuxes video, audio, and subtitle streams into a Matroska MKV container without re-encoding. |
| WebM video | `webm` | Remuxes compatible video and audio streams (VP8/VP9/AV1 and Vorbis/Opus) into a WebM container without re-encoding. Subtitles are left out because WebM cannot store them. |

Inputs: `*.json;*.yaml;*.yml;*.toml;*.csv`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| JSON data | `json` | Converts YAML, TOML, or CSV files to formatted JSON. CSV rows produce arrays/objects whose cell values are kept as text. |

Inputs: `*.json;*.yaml;*.yml;*.toml`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| YAML data | `yaml` | Converts JSON or TOML files into YAML. |
| TOML data | `toml` | Converts JSON or YAML files into TOML. Requires a top-level object/table and no `null` values. |

Inputs: `*.json;*.yaml;*.yml`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| CSV table | `csv` | Converts JSON or YAML arrays of objects into CSV written with a UTF-8 BOM for Excel compatibility. |

Inputs: `*.md;*.markdown`

| Convert to | `--to` | What it does |
| --- | --- | --- |
| HTML page from Markdown | `html` | Renders Markdown files to a standalone HTML document. Raw HTML inside the Markdown is escaped, so it shows as text and does not run. |

## YouTube downloader

Extension id `youtube-downloader` (version 1.0.0, MIT license, requires WindowCraft 1.6.0 or newer). Runs `youtube-downloader.exe --json --lang <tag> --to <mp4|mp3> --out <folder> -- <link>`.

### Download from YouTube

Saves a single YouTube video as MP4 video or its audio track as MP3 sound only, with metadata stripped from the saved file. Paste a link into the field, pick MP4 video or MP3 sound only in Save as, and click Download. The Download button stays disabled until the link is an `http` or `https` address on `youtube.com`, `youtu.be`, or `youtube-nocookie.com` (or a subdomain) with a path or query after the host. Any other link shows "This extension does not take this link." Save to defaults to the Downloads folder until you pick another folder with Browse. The link, Save as choice, and folder stay in memory until WindowCraft closes and are not written to disk.

The first download fetches yt-dlp, ffmpeg (`yt-dlp/FFmpeg-Builds`, GPL shared build: `ffmpeg.exe`, `ffprobe.exe`, and their DLLs), and Deno from their GitHub releases (about 150 MB). Each file is verified against the SHA-256 listed on GitHub or in the release checksum file. The extension checks for a new yt-dlp release once a day. When GitHub cannot be reached, it uses the yt-dlp copy already on disk. Each output file takes the video's title without the video ID, gets cleaned with the metadata stripper code, and moves into your chosen folder. If that name is taken, the new file gets ` (2)`.

Changes: Creates `<title>.mp4` or `<title>.mp3` in the chosen folder. The first download creates `extensions\youtube-downloader\data\tools` in the data folder (about 300 MB). Parts, yt-dlp's temporary files, and Deno's cache go to `data\staging`, which is emptied after every download. A cancelled download leaves its parts in `data\staging` until the next download empties that folder first.

Undo: Delete the saved file. Click Uninstall to delete the tools.

Note: yt-dlp runs with `--ignore-config`, `--no-cache-dir`, `--no-cookies`, and `--no-playlist`. It writes or embeds no info JSON, description, thumbnail, subtitles, comments, chapters, or metadata. Downloads use Windows `curl.exe` and unpacking uses Windows `tar.exe`. Clicking Cancel ends yt-dlp, ffmpeg, Deno, and curl together with the extension.
