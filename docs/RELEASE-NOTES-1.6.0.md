<!-- Made by Nordan -->
# WindowCraft 1.6.0

Extensions can take a web link instead of files, and the YouTube downloader of 1.2 to 1.4 is back as an extension.

## Link extensions

An extension's list entry can have `link` in its `ui` block in place of the file picker fields `dialog`, `files` and `patterns`. It holds a placeholder text and 1 to 8 hosts, such as `youtube.com`. The extension's group then has a field for the link, the button from the list entry and a "Save to" line with the Downloads folder and a Browse button. The button stays off until the link is an http or https link to one of the hosts or a subdomain of one, with no user name in it and something after the host. Any other link shows "This extension does not take this link." WindowCraft runs:

```
<exe> --json --lang <tag> [--to <value>] --out <folder> -- <link>
```

The link and the folder are kept until WindowCraft closes and are not written anywhere. Like file runs, these runs stay out of `windowcraft.log`. An entry with `link` and a file picker field, or with `link` and patterns in its list, is left out. WindowCraft 1.5.x leaves every entry with `link` out of its list, because the file picker fields are missing.

An update of an extension now keeps the `data` folder inside the extension's folder, so tools an extension fetched for itself are not downloaded again. Uninstall still deletes the whole folder.

## YouTube downloader

YouTube downloader 1.0.0 (by WindowCraft Dev Team, MIT) is in the extension list and needs WindowCraft 1.6.0. It saves one video as MP4, with H.264 and AAC when YouTube has them, or only its sound as MP3. The first download fetches yt-dlp, ffmpeg and Deno from their GitHub releases, about 150 MB, checks each against the SHA-256 GitHub lists for it, and keeps them in the extension's `data` folder, about 300 MB on disk. A new yt-dlp is looked for once a day.

yt-dlp runs without an account, cookies, cache or config files, and writes or embeds nothing besides the video. Its temporary files and Deno's cache stay in the extension's `data\staging` folder. The file is named after the video's title, without the video id, and is cleaned with the metadata stripper code before it is moved into the chosen folder. Cancel also ends yt-dlp, ffmpeg and Deno.

## Tested

`cargo clippy --workspace --all-targets --release -- -D warnings` has no warnings. `cargo test --release --workspace` passes 564 tests, 0 fail, and 28 are ignored: the live tests and the screenshot renders. New tests cover the `link` rules, the link check, the arguments, the kept `data` folder and the extension's group on the page. The group was checked in rendered screenshots in English and Polish. `cargo build --release --locked` builds 1.6.0.

The extension was run on this computer outside WindowCraft: it fetched the three tools and saved a video as MP3 and as MP4, and ffprobe found no title, link or encoder version in either file. Ending the extension during a download also ended both yt-dlp processes, and nothing was left in the chosen folder.

Not tested: the whole flow in WindowCraft with real clicks, in the VM or anywhere else, and the ARM64 builds of the extension and its tools.
