<p align="center">
  <img src="src/logo.svg" width="84" alt="" />
</p>

<h1 align="center">Hindsight <sup><code>BETA</code></sup></h1>

<p align="center">
  <b>The lightweight game clipper for Windows.</b><br />
  Free and open source. No account, no ads, no watermark, no tracking.
</p>

<p align="center">
  <a href="https://github.com/aattiaibrahim/hindsight/releases/latest"><b>⬇ Download for Windows</b></a>
  &nbsp;·&nbsp;
  <a href="https://aattiaibrahim.github.io/hindsight/">Website</a>
  &nbsp;·&nbsp;
  <a href="https://aattiaibrahim.github.io/hindsight/changelog.html">What's new</a>
</p>

<p align="center">
  <img src="docs/screenshots/library.jpg" alt="Hindsight's library: clips by game and day, with tags and game logos" width="900" />
</p>

<table>
  <tr>
    <td width="50%" valign="top"><b>Replay buffer on your GPU</b><br />NVIDIA, AMD or Intel. Press <code>Alt+F10</code> and the last few minutes are saved in under a second.</td>
    <td width="50%" valign="top"><b>Trim, tag and share</b><br />A frame-exact Studio, coloured tags, and links that play right inside Discord.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><b>Go live</b><br />Stream to Twitch, YouTube or Kick from the same capture, while clips keep working.</td>
    <td width="50%" valign="top"><b>Keeps your library tidy</b><br />To trim, Cleanup, Kept, duplicates, and a copy of everything on your NAS.</td>
  </tr>
</table>

## Screenshots

<table>
  <tr>
    <td width="33%"><img src="docs/screenshots/studio.jpg" alt="Studio: trim timeline, audio lanes and shortcut keys" /><br /><sub><b>Studio</b>: crop, split, cut and mix, with the keys on every button</sub></td>
    <td width="33%"><img src="docs/screenshots/live.jpg" alt="The Live page" /><br /><sub><b>Live</b>: go live from the same capture</sub></td>
    <td width="33%"><img src="docs/screenshots/totrim.jpg" alt="To trim" /><br /><sub><b>To trim</b>: every clip you haven't cut down yet</sub></td>
  </tr>
  <tr>
    <td width="33%"><img src="docs/screenshots/whatsnew.jpg" alt="What's new in Notifications" /><br /><sub><b>What's new</b>: new features, one card each</sub></td>
    <td width="33%"><img src="docs/screenshots/tags.jpg" alt="Tagging a clip" /><br /><sub><b>Tags</b>: colour-code clips and filter by them</sub></td>
    <td width="33%"><img src="docs/screenshots/appearance.jpg" alt="Appearance settings" /><br /><sub><b>Appearance</b>: themes, accents and icon styles</sub></td>
  </tr>
</table>

## Features

- **Save the moment**: the last 15 seconds to 20 minutes with `Alt+F10`, or record with `Alt+F9`. The buffer lives in RAM, so there are no constant SSD writes.
- **Light on your game**: your graphics card's own video chip makes the video, so your game keeps its power (about 3% of one CPU core at 1080p60). [How it compares with Medal, Ascent, NVIDIA and OBS](https://aattiaibrahim.github.io/hindsight/features.html#compare).
- **Auto clips**: League of Legends, Counter-Strike 2, Rainbow Six Siege and Fortnite kills, and Teamfight Tactics wins, 3-star units and late knockouts, save themselves for you to keep or drop.
- **Sorted for you**: clips go into a folder per game, with the game's official logo. Setup finds your clips from Medal, OBS, NVIDIA and other recorders too.
- **Studio**: frame-exact trims in seconds, crop, split, cut, speed up, hide a private moment, audio lanes for game, mic and Discord, vertical Shorts, and shortcut keys.
- **Fix a frozen clip**: if the picture froze but the sound saved, record the match's replay and Hindsight puts your sound on it, lined up for you.
- **Your match**: Valorant, Rainbow Six Siege and League clips open with the match beside the video: your stats, your kills and deaths above the timeline, the rounds or gold lead, the whole lobby and who was streaming. Counter-Strike 2 clips show your kills and deaths too, and Deadlock clips can show the result, heroes and souls. Your Discord status shows the mode, score and song while you play.
- **Share**: one click uploads and copies a link that plays in Discord (Catbox, Litterbox, a Discord webhook or Streamable). You can share or save just the sound, too.
- **Same aim in every game**: type your sensitivity once and get the matching numbers for 20 other games.
- **Live streaming**: Twitch, YouTube, Kick or any RTMP server, with a connection test and automatic reconnects. Turn it on in Settings → Connections.
- **Your NAS**: clips copy to a network folder in the background, checked byte for byte, and never while you're playing.
- **Stream Deck plugin**, a local API, themes, accent colours and icon styles.

<details>
<summary><b>Every feature in detail</b></summary>

- **Replay buffer on your GPU**: NVENC, AMD AMF or Intel Quick Sync (see [Graphics cards](#graphics-cards)). AV1, HEVC or H.264, 15 s to 20 min, constant-quality mode. **Auto** (the default) checks what your GPU can encode and uses the best: AV1 on an RTX 40/50, a Radeon RX 7000 or an Intel Arc, else HEVC, else H.264. A saved choice your GPU can't do falls back the same way.
- **Buffer in RAM by default**: no constant SSD writes. A disk mode remains for very long buffers.
- **Auto clips** (Settings → Recording → Auto clips, off by default): League of Legends, Counter-Strike 2, Rainbow Six Siege and Fortnite kills, from every kill to only the biggest, and Teamfight Tactics wins, your 3-star units, and knockouts in fights you win once 3 or fewer players are left. TFT doesn't say who caused a knockout, so some may be someone else's. **Save my deaths too** adds a short clip of each League death, named after who killed you. They wait on the Auto clips page; ones you don't keep go to the Recycle Bin after 7 days (you can change that).
- **Clips that don't repeat**: saving again soon after a clip only keeps what's new, and within 10 seconds the last clip gets longer instead. Can be turned off.
- **Record only the game** (NVIDIA, off by default): keeps notifications and other windows out of your clips while a game fills the screen.
- **Hide my screen when I alt-tab** (NVIDIA, off by default): clips freeze on the game's last picture while you're out of a fullscreen game, with the length and sound kept.
- **Tray icon shows a red dot** while capturing, like OBS.
- **Save clip hotkey** (default `Alt+F10`). Clips from a detected game go to `Videos\Hindsight\<Game>\`; everything else goes to `Videos\Hindsight\Desktop\`.
- **Full recording** (default `Alt+F9`, or the Record buttons). It reuses the same capture, so there's no second encoder. A crash mid-recording is recovered on the next start, and recording stops by itself if the disk drops below 1.5 GB free.
- **Clip health check**: finds clips that won't play properly (common with NVIDIA and OBS MP4s after a driver hiccup or crash), marks them in the library, and heals them: you review each one (the part that would be kept plays first) and choose whether to cut it down to its good part, without re-encoding. The original goes to the Recycle Bin; clips on a NAS are never replaced, only copied. It runs only while no game is in front, on the GPU's video decoder, and stops the moment a game starts.
- **Game detection**: known game exes, game-library installs (Steam, Epic, Riot, Xbox, GOG, Ubisoft, EA, Rockstar, Battle.net) and fullscreen apps. Browsers, Discord, launchers and so on count as Desktop. Steam and Epic games get their store names, and a clip saved while you're tabbed out of a game that's still running goes to that game.
- **Capture always runs at below-normal CPU priority**, so games get the CPU first.
- **Win+P safe capture**: the monitor is re-picked within about 1 s after Win+P, a resolution change or a monitor being plugged in. Modes: follow primary, follow cursor, or one fixed monitor.
- **Tray app**: left-click opens a quick flyout (save 30 s / 60 s / full, monitor mode, last clips); right-click shows a menu. Closing the window keeps it running in the tray.
- **Launch with Windows** (starts in the tray), single instance.
- **Library**: clips grouped by day and game, with search, thumbnails, codec and length.
  - Each game shows its own logo: its official Steam icon, else its program's icon (found from the game you played, Steam, Epic, Battle.net and Riot installs), else the icon on the game's official website, which is found through Wikidata (Minecraft, Roblox, Star Citizen…). Only the game's name is sent, and only while Online game logos is on. You can also pick a picture yourself. Games saved under different spellings are offered a merge: case, spaces, punctuation, editions and platforms ("Minecraft Windows 10 Edition", "Java Edition", "Game of the Year Edition"), publisher names ("Tom Clancy's") and folders named after a program file ("SpeciesUnknown-Win64-Shipping") don't make a different game. Merging brings subfolders along.
  - Clips in folders inside a game's folder (`<Game>\my best plays\`, up to three deep) count as that game's, here and on the NAS.
  - **On this day**: clips from this date in earlier years ("1 year ago today") at the top, as a stack of cards with the games in them; open one to see that day's clips.
  - **Game finder** (Settings → Storage, under more options; optional, one 106 MB download): clips in folders that don't name a game (OBS, Desktop, Screen Recording, other recorders), your edit folders and folders you mark as not a game are compared with your sorted clips, on this PC while you're not gaming. Sure matches come ticked; close calls come unticked with the likeliest 2–3 games as one-click choices. Hover a clip to see it play, click it for a full player with a scrubber. Pick **Not a game** to keep footage in Desktop, or **+ New game…** to name one you haven't sorted yet (your folders and Steam games are suggested as you type). Folders you mark as not a game are never offered as the answer. Its matches are waiting in Cleanup (and Notifications), and a folder it looks through says so at the top, with a Review button. A game's folder has **Check folder…**: a quick look (from what's been looked at, instant) or a full scan finds clips of another game in it, like one saved while another game was in front; nothing moves until you review them. Nothing moves until you press Move, and it can be undone.
  - **Rename**: click a clip's name at the top of Studio and type. Its NAS copy is renamed too, its share links and marks follow it, and Undo puts the old name back.
  - **File names** (Settings → Storage): new clips are called "Valorant 2026-11-22 14-05-33" by default; pick another order, US or day-month dates, 12-hour time, or your own template ({game} {date} {time} {date-us} {date-eu} {time12} {year} {month} {day} {hour} {minute} {second} {pc}). The PC's name is only added if you tick it.
  - **Move to…**: select clips (Ctrl+click or Shift+click), press Move to… and pick any folder (with its logo) or type a new one. They move on this PC and the NAS together, and Undo puts them back.
  - Sound-only files (some recorders save a clip with no video) are marked **No video** rather than damaged.
  - Only the clips near the screen load, newest requests first, and thumbnails and lengths are kept on the app's own folder, so big libraries and clips on a hard drive open quickly. **Prepare thumbnails ahead of time** makes them all in the background while you're not gaming.
  - A NAS icon on each clip: a check when it's safely on the NAS, a minus when it isn't copied yet, an arrow when it's only on the NAS.
- **NAS library** (Settings → Storage → NAS):
  - **Connect** like any NAS app: the NAS's address, the user you made on it and its password, then pick the shared folder from a list. No `\\` paths to type and no opening the share in File Explorer first. Windows does the signing in (the same connection Explorer makes, at the same speed), and **Remember** keeps the password in Windows Credential Manager, so it reconnects by itself after a restart or a NAS reboot. Hindsight never stores it. Clear errors for a wrong password, a NAS that's off, or a user without access. **Pick a folder instead** still takes a mapped drive or any folder.
  - On TrueNAS: Credentials → Users → Add, with **SMB User** ticked (for example `hindsight`), then give it access to the clips share (Shares → the share → Edit Filesystem ACL, or make the user the dataset's owner).
  - Clips save to this PC first, so saving stays instant and works offline. They then copy in the background to a network folder in the same `<Game>\` layout. Each copy is read back from the NAS and checked byte for byte (SHA-256) against the original before it counts.
  - Several PCs can share one NAS: a name that's taken gets " (2)" (or tick "Add this PC's name" in Settings), and clips from other PCs show up in the library.
  - Copying waits until your game is closed (in front or tabbed out of) and stops between files if one starts, so it never costs frames. **Sync while you play** keeps it going instead.
  - The side menu shows it, above Settings, while there's something to copy or a problem; click it (or Ready, once all is copied) for when it last synced, which game it's waiting for, Sync now, Stop and the recent activity.
  - A copy goes to a hidden file first and counts only once it's checked, so a crash, a restart, an update or a pulled cable never costs a clip: that clip is copied again, and leftovers are cleaned up at start. Updates wait until a copy is done.
  - Optionally, the local copy goes to the Recycle Bin once its NAS copy is checked identical.
  - Progress shows in the sidebar and in Settings: clips and GB left, percent, speed and time left.
  - Edits stay in step: a clip you trim, heal or export in place replaces its NAS copy (verified the same way); the old NAS version is kept in a hidden `.hindsight-replaced` folder for 30 days. Clips that are only on the NAS are never replaced, since a network folder has no Recycle Bin.
  - **Hindsight Server** runs on the NAS (TrueNAS or any Docker host): the library in any browser at home, with share links, montages and "On this day". See [server/README.md](server/README.md).
  - Other recorders' clips (Medal, NVIDIA, OBS) aren't copied until you move them into Hindsight's folders; the setting says so and has a button for it.
- **To trim**: the clips you haven't cut down yet. It learns how long each app's saves are from your library, so clips from other recorders are judged by their own length, and it remembers which clips Hindsight saved whole.
- **Collections**: group clips from any game on their own page, without copying them. Open one as a folder to bring all its clips into After Effects, Premiere Pro or any editor.
- **Lobbies and streamers** (Settings → Connections → Match stats, off by default; Twitch and Kick are under Streamers in my matches): Valorant, Rainbow Six Siege and League of Legends clips show everyone in the match by team, with a link to each player's tracker page, a button that copies their name, and who was live on Twitch or Kick at that moment. It looks after you close the game, or in Valorant's menus. See the [setup guides](https://aattiaibrahim.github.io/hindsight/guides.html).
- **Deadlock matches** (Settings → Connections → Match stats, off by default): a Deadlock clip shows whether you won, every hero's K/D/A and souls, and your team's soul lead. It sends your Steam ID to deadlock-api.com, which is run by fans, not by Valve, and may not have every match.
- **Stats**: your win rate, K/D, best maps and every match with its clips, for Valorant, Rainbow Six Siege, League of Legends, Counter-Strike 2 and Teamfight Tactics (there, your average place and top 4s). Valorant's come from the matches Hindsight looked up for your clips, Siege's from its saved replays, and the others from matches that ended while Hindsight was running. Kept on your PC for good, at about 0.2 MB per 1,000 matches.
- **Discord status** (Settings → Connections → Discord): the game you're playing, with the mode, score and who's winning in Valorant, Rainbow Six Siege and Counter-Strike 2, the map (its picture in the corner, with the score when you point at it), your K/D in Siege and CS2, a finished Siege match's result for 3 minutes, and the song you're listening to. With no game open, it shows After Effects, Premiere Pro or Photoshop, and your project's name if you turn that on. The match and the song can each be turned off.
- **Medal uploads**: sign in on Medal's own page to bring in clips you uploaded to medal.tv, unlisted and private ones too, without the watermark.
- **Clips from other recorders**: Medal, OBS, NVIDIA, Ascent, AMD ReLive, Xbox Game Bar, Outplayed, Insights Capture, SteelSeries Moments and Streamlabs folders are found (from their own settings where they keep them) and shown in the library in place, grouped by game. Nothing is moved or copied. Any other folder can be added too.
- **Duplicates** (Cleanup): the same clip saved in two places (a copy instead of a move, Medal's Clips and Imported, Ascent's Clips and Downloads) is found by size and a fingerprint of its start and end, confirmed by reading it whole. OBS remuxes (the MKV next to the MP4 made from it, even named a few seconds apart) and smaller re-encodes are found too. One button removes every extra copy (the better one is kept), or review them one by one side by side. The search is remembered until your clips change and never runs while you play.
- **Sensitivity** (its own page): your sensitivity and mouse DPI from one game, turned into the same aim in VALORANT, Counter-Strike 2, Overwatch 2, Rainbow Six Siege, Apex Legends, Call of Duty, Fortnite, Deadlock, Marvel Rivals, Battlefield 6, Destiny 2, Marathon, Escape from Tarkov, Hunt: Showdown, Rust, Space Marine 2, The Finals, ARC Raiders, Delta Force, Halo Infinite and Team Fortress 2. Scopes are included for the first four. Siege's multiplier and scopes can be filled in from its settings file, which is only read, never changed.
- **Counter-Strike 2 kills and deaths**: new clips show them above the timeline; click one to play from just before it.
- **Show keys on clips** (Settings → Recording → More options, NVIDIA, off by default): W, A, S, D, Q, E, Space and the two mouse buttons, drawn on the clip in Studio, never in your game. Only those nine are noted, they're kept inside the clip's file, and never in Riot's games.
- **Performance mode** (top of Settings → Recording): pauses auto clips, keys on clips, separate app sound tracks and the live score on Discord, and puts them back when you turn it off. Video quality stays the same.
- **Combine clips**: a clip that carries on from the one before has a Combine button, or select several and set the order. Nothing is re-encoded, and footage saved twice is kept once. Kill and death markers keep their place. Undo brings the originals back.
- **Overlapping clips** (Cleanup): a short clip inside a longer one, or two that share footage, found by their sound and picture and never during a game. Remove the shorter one, join the two, or cut the repeat; nothing is removed without asking.
- **Move into Hindsight**: tidies a linked folder into Hindsight's layout (`<Game>\<Game> <date time>`), merging game names across spellings.
  - Same-drive moves are instant renames. Other drives copy, read the copy back and compare it byte for byte, and only then remove the original.
  - It runs in the background with progress and Stop in the side menu, and waits while you play or a clip is saved.
  - Every move is logged as it happens, so **Undo** puts everything back, even after a crash.
- **Share** (Share on a clip, or the Share box in Studio; set up under Settings → Connections):
  - Uploads the clip and copies a link. The clip is first turned into an H.264 MP4 that plays inside Discord for everyone, no Nitro needed.
  - **Catbox** (free, no account, permanent, up to 200 MB) and **Litterbox** (free, temporary, up to 1 GB) give direct links that play inline in Discord. A clip over 200 MB starts on Litterbox; Catbox isn't offered for it.
  - A **Discord webhook** posts the clip straight into a channel, compressed under Discord's 20 MB. Links from the other services can be posted there too.
  - **Streamable** needs an account.
  - Optional auto-upload of every new clip, ShareX-style.
  - The webhook address and Streamable password are stored encrypted with Windows DPAPI, never in settings.json.
- **Save sound**: a short chime when a clip or recording is saved, a low tone if it fails (can be turned off).
- **Open file**: any video or MP3, from any folder; it shows up under "Imported".
- **Audio tracks in the editor**: each track (desktop sound, microphone, Discord) gets its own lane under the timeline with its waveform, so you can see where the action is. Drag across a lane to mute that part, mute a whole track, or make a track louder or quieter (±20 dB). The changes go into the saved trim, export or compress. **Save as MP3** (in Share) saves the trimmed part as an MP3, all tracks mixed or one on its own.
- **Mic volume** (Settings → Sound): makes the microphone louder or quieter for everything you record, ±20 dB, applied straight away without restarting the buffer.
- **Damaged section**: every clip the health check finds broken, in one place, with the same date timeline as the library. A badge on the sidebar shows how many there are.
- **Studio**: preview, drag in/out handles, one frame-exact **Save trim** that re-encodes only the moment before the first keyframe (under a second) and copies the rest untouched, so it takes a few seconds and keeps full quality. The arrows at the top (Page Up and Page Down) go to the previous and next clip in the list you came from.
  - **Split, cut out, speed up**: split at the playhead, then cut a part out or run it at 2x to 16x, muted if you like.
  - **Hide a part**: split around a moment, pick the part and choose Hide. A plain screen ("Private moment", "Alt-tabbed" or your own words) covers the picture, with the sound left on unless you mute it; the clip keeps its length. Sharing and exports wait until you've saved, because the original file still shows the hidden part. With **Replace original** on, that original goes to the Recycle Bin; otherwise it stays in your library.
  - **Make a Short**: a vertical 9:16 copy for YouTube Shorts, TikTok and Reels: cropped, fitted over a blurred fill, or with your facecam on top.
  - **Fix a frozen clip**: record the match's replay and Hindsight puts the clip's original sound on the replay's picture, lined up by the game's sound. Open the frozen clip to start, or save a clip of the replay and Hindsight offers it. Both originals are deleted once the new clip is saved, unless you untick it, and you can undo it.
  - **Leave while it saves**: go back to your library during a save; the clip can't be edited until it's done. Leaving with unsaved edits asks first.
  - **Smooth scrubbing**: clips from other recorders that keep keyframes far apart (dragging through them looked frozen or torn) get a preview copy made on the GPU with a keyframe every half second, kept in a cache. Edits still use the original.
- **Per-file tools**: make an MP4 (the same video, quick and lossless, or H.264, which plays everywhere) as a copy or in the clip's place, audio only (MP3), compress to 10, 25, 50, 100, 200, 300 or 500 MB. A replaced original goes to the Recycle Bin (on a NAS, it's set aside for 30 days). Settings → Storage → Save clips as can change every new clip to MP4 by itself.
- **Montage** (the Montage page): pick a length (30 s to 10 min), which clips (random, a date range, trimmed or untrimmed ones), a game, and how much of each clip (the end, where a replay's action usually is, the middle or the start). Then edit it on a timeline: a preview with play, previous and next clip (Space plays), Add clips, drag clips to reorder, drag their edges to trim, a music track with the song's waveform, a volume for each clip and the song, and cuts, fades through black or crossfades between clips. It's saved as an H.264 MP4, 720p to 4K at up to 120 fps, in `Videos\Hindsight\Montages`.
- **Beta tools** (Settings → App → Help and about): **Run diagnostics** saves a text file in Downloads with your PC, GPU and driver, every audio output and what's playing on it, Hindsight's settings, folders, status and recent messages (and for a clip: its tracks, how loud each is, and how far apart its keyframes are) (your Windows user name, NAS name, email and webhook are left out) to attach to a bug report. **Report a problem with this clip** in the editor adds that clip's details. A thank-you list for the early users and beta testers.

- **Background noise** (Settings → Sound, off by default): takes fans, hiss and most keyboard clicks out of your mic in new clips, some of it or most of it. For a clip you already have, use **Remove noise** on the microphone track in Studio.
- **Audio**: desktop sound (track 1), the microphone (mono by default, track 2) and Discord on its own track (track 3, left out of desktop sound, Windows 10 2004 or later), all on by default. Synced to video within about 10 ms. Exports and compresses mix the tracks into one.
- **Replace original** option: trims, exports and compresses overwrite the edited file, and the old one goes to the Recycle Bin.
- **Performance test** (Performance page, shown when **Settings → App → more options → Benchmark mode** is on): compares your game's FPS, 1% lows and GPU time per frame with nothing recording vs Hindsight, OBS replay buffer, NVIDIA Instant Replay, Medal and Ascent. Hindsight switches each recorder on and off by itself (it opens and closes OBS, Medal and Ascent, and presses your NVIDIA Instant Replay shortcut), so you just keep playing, and puts them back the way they were afterwards. After a warm-up, runs alternate nothing → recorder → nothing over several rounds in a shuffled order; each recorder is compared with the runs either side of it, and results carry 95% confidence ranges, so differences inside the game's own noise are reported as "no measurable cost". Every run is checked (game in front, the right recorder encoding, nothing else encoding), and it warns about drift, V-Sync, FPS caps, CPU-bound scenes and recorders set to a different resolution, FPS or buffer length. Frame times come from Intel PresentMon. **Share on GitHub** sends your results to the [benchmarks](benchmarks/README.md) page.

</details>

## Install

Windows 10 or 11, with an NVIDIA (GTX 10-series or newer), AMD or Intel graphics card. AV1 needs an RTX 40/50, a Radeon RX 7000 or an Intel Arc.

Download the installer from the [latest release](https://github.com/aattiaibrahim/hindsight/releases/latest) and run it. Hindsight updates itself after that.

<details>
<summary><b>Windows blocked the download or the installer</b></summary>

Hindsight's installer isn't code-signed yet, so Windows may stop it:

- **SmartScreen** ("Windows protected your PC"): click **More info**, then **Run anyway**. In Edge, open the download's **…** menu, choose **Keep**, then **Keep anyway**.
- **Smart App Control** (no "Run anyway" button at all): it blocks every app that isn't code-signed. In Windows Security, open **App & browser control → Smart App Control settings**. If it's On, turning it Off lets Hindsight install and update. On some versions of Windows it can't be turned back on without resetting Windows, so it's your call.
- **Controlled folder access** (clips fail with "No such file or directory"): ransomware protection is stopping Hindsight from writing to Videos. In Windows Security, open **Virus & threat protection → Manage ransomware protection → Allow an app through Controlled folder access**, and add `%LOCALAPPDATA%\Hindsight\Hindsight.exe` and `%LOCALAPPDATA%\Hindsight\ffmpeg\ffmpeg.exe`. Or choose a clips folder outside Videos in Settings.
- **Anti-cheat**: Hindsight never injects anything into games. It captures the screen the way Windows' own Game Bar does, so it's safe with Vanguard, Easy Anti-Cheat and BattlEye.

</details>

## Feedback

Hindsight is in beta. Found a bug? Open a [bug report](https://github.com/aattiaibrahim/hindsight/issues/new?template=bug_report.yml) and attach the diagnostics file (Settings → App → Help and about → Run diagnostics). Have an idea? Open a [feature request](https://github.com/aattiaibrahim/hindsight/issues/new?template=feature_request.yml).

<details>
<summary><b>Coming later</b></summary>

- Cloud storage for your clips, with a Hindsight account to go with it, and iOS and Android apps. Hindsight doesn't need an account today.
- Per-game profiles, more per-app audio tracks, the in-game overlay, text and transitions in montages, and HDR tone-mapping.

</details>

---

## For developers

### How it works (native engine, default)

This is the engine on NVIDIA GPUs. The pipeline works the same way OBS's does. Everything stays on the GPU, and audio and video share one clock:

1. **Windows Graphics Capture** hands Hindsight each frame as a texture on the GPU that drives the monitor.
2. **The D3D11 Video Processor** converts and resizes it to NV12 on the GPU, at any output size including 4K and 720p.
3. **NVENC, called directly** (`src-tauri/src/native/nvenc.rs`), encodes AV1/HEVC/H.264 with constant quality and a keyframe every second.
4. Encoded packets go into a **RAM ring**, stamped on the shared high-precision clock (QPC).
5. **WASAPI audio** chunks carry Windows' own capture timestamps and go into RAM rings at their exact time on the same clock. Saving cuts video and audio for the same time window, so sync is built in (measured within about ±5 ms) and can't drift.

Measured on an RTX 5080 at 1080p60: about 2.5 ms of GPU encode per frame, about 3% of one CPU core for the whole capture, and a 12 s clip saved in under 1 s. Recordings stream to disk as they go, so a crash leaves parts that are recovered on the next start.

If the native engine can't start (driver problem), Hindsight falls back to the FFmpeg engine below.

### Graphics cards

`src-tauri/src/encoders.rs` picks the video encoder once, with a short test encode of each candidate, so a missing or old driver is skipped instead of breaking recording:

| GPU | Encoder | Engine |
| --- | --- | --- |
| NVIDIA (GTX 10-series or newer) | NVENC | Native (above) |
| AMD | AMF (`h264_amf`, `hevc_amf`, `av1_amf`) | FFmpeg |
| Intel | Quick Sync (`h264_qsv`, `hevc_qsv`, `av1_qsv`) | FFmpeg |
| Anything else | Windows Media Foundation (the GPU's own encoder through Windows, else Microsoft's software one) | FFmpeg |
| Windows "N" without Media Foundation | OpenH264 on the CPU | FFmpeg |

AV1, HEVC and H.264 are each tested, and Auto records the best one the card has. Trimming, exports, compressing, healing, montages and scrub previews use the same encoder; on NVIDIA they're unchanged. On other GPUs an exact trim re-encodes the whole range (still frame-exact), and Compress makes the picture smaller if the encoder overshoots the size. `HINDSIGHT_ENCODER=amf|qsv|mf|openh264` forces one, for testing.

### How it works (compatibility engine)

ffmpeg's `ddagrab` captures the monitor on the GPU and feeds frames straight into NVENC, with no CPU copy. On AMD, Intel and other GPUs each frame is copied off the GPU and converted to NV12 on the CPU first, then encoded on the GPU's own encoder. Output goes to 2-second MKV segments in a rolling ring. In RAM mode, ffmpeg streams each finished segment to Hindsight over localhost and nothing touches the disk. In disk mode, segments go under `%LOCALAPPDATA%\com.rewind.app\buffer`. Saving joins the newest segments without re-encoding (`-c copy`), so it is instant and lossless.

A supervisor thread (`src-tauri/src/engine.rs`) checks the monitor layout every second. If it changes, or ffmpeg exits, it starts a new capture "generation" on the right monitor. ffmpeg runs in a Windows job object, so it always dies with the app.

### Stream Deck and other tools

- **Stream Deck plugin**: download `Hindsight.streamDeckPlugin` from the [latest release](https://github.com/aattiaibrahim/hindsight/releases/latest) and double-click it (do the same to update it). Its keys look like the app's own buttons. It has four actions:
  - **Save Clip**: full buffer or a set length per key.
  - **Record**: turns red and shows the timer.
  - **Replay Buffer**: on/off.
  - **Clip Quality**: switches resolution and quality per key, e.g. "1080p High" or "4K Max".
- **No plugin needed**: Stream Deck's built-in *Hotkey* action works with `Alt+F10` / `Alt+F9`, or run `Rewind.exe --save-clip [seconds]`, `--toggle-record` or `--toggle-buffer`.
- **Local API** (127.0.0.1:52371 only, header `X-Rewind: 1` required): `GET /status`, `POST /save?seconds=30`, `POST /record/toggle`, `POST /buffer/toggle`, `POST /quality?height=1080&cq=22`.

### Quality

Clip resolution can be **same as screen** (captured fully on the GPU), 4K, 1440p, 1080p or 720p. A different size is resized on the CPU, at about 1–5% CPU. Quality presets are Small / Balanced / High / Max, with a CQ slider for fine-tuning.

### Safety

- An edit only replaces the original after the new file is checked: it must be non-empty, readable and about the right length. The original goes to the Recycle Bin, never straight to deletion.
- Settings are written atomically. A corrupted settings file falls back to defaults and is kept as `settings.json.bak`.
- Settings values are clamped to usable ranges. If a hotkey can't be registered, the previous one is restored.
- Clip names never overwrite an existing file. Saving needs at least 300 MB free.
- Every file is written under a hidden name and only gets its real one when it's complete: saved clips, edits, NAS copies and moves. A shutdown or crash mid-write leaves your files as they were, and leftovers are cleaned up at the next start.
- When Windows shuts down, signs out or an installer needs Hindsight closed, it finishes a recording or a save and quits (it stays in the tray otherwise), and starts nothing new once Windows is shutting down.
- ffmpeg runs in a job object, so it can't outlive the app.

### Tests

```powershell
cd src-tauri
cargo test                                   # unit + file-tool tests (HINDSIGHT_ENCODER=mf runs them on Windows' encoder)
cargo test live_ -- --ignored --nocapture    # real capture: buffer, clip, recording, recovery
```

### Develop

Requirements: Rust, Node + pnpm, Visual Studio C++ Build Tools. The media tests make their sample clips with NVENC, so they need an NVIDIA GPU.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\get-ffmpeg.ps1   # once: LGPL FFmpeg + PresentMon into vendor\
pnpm install
pnpm tauri dev
```

Build an installer with `pnpm tauri build`. It bundles FFmpeg next to the app.

### License notes

Hindsight bundles an LGPL build of FFmpeg and Intel's PresentMon (MIT, for the Performance test). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Hindsight isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
