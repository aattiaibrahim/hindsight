/**
 * What changed in each version, newest first: shown in Notifications as "What's new"
 * (Notifications.tsx). It ships inside the app, so it needs no internet. Each release
 * adds its entry here, with the same text as its GitHub release notes.
 */
export type ChangelogEntry = {
  version: string;
  /** RFC 3339 */
  date: string;
  notes: string;
  /** One line for What's new's list (else the notes' first sentence) */
  title?: string;
  /** What kind of change it mostly is: a pill beside the title */
  tag?: "new" | "improved" | "fixed";
  /** New features to show off in What's new, a card each (the notes fold away under them) */
  features?: Feature[];
  /** The notes as separate changes, each ticked; one that didn't hold is crossed out and
   *  says which version really fixed it. Without these, the notes show as they are. */
  items?: { text: string; reallyFixedIn?: string }[];
};
/** A new feature's card: an icon on a coloured tile, its name, one line, and where "Try it" goes. */
export type Feature = {
  icon: "tag" | "kept" | "trim" | "live" | "intro" | "keys" | "tracks" | "music" | "screen" | "sound" | "stream";
  color: string;
  title: string;
  text: string;
  /** A page to open (App's view) … */
  go?: string;
  /** … or a setting: its place in Settings and the words of its label, which glows when you get there. */
  setting?: { place: string; label: string; where: string };
  button?: string;
};

/** What's being worked on or planned, for What's new's "On the list" line. Edit with each release. */
export const ON_THE_LIST: string[] = ["Apps on their own tracks for AMD and Intel graphics", "Shared streamer links", "Per-game settings"];

export const CHANGELOG: ChangelogEntry[] = [
  {
    version: "0.1.259",
    title: "Switching game keeps your date",
    tag: "new",
    date: "2026-12-19T02:34:44Z",
    notes: "Switching game, filter or sort in Clips now keeps you on the date you were looking at, instead of jumping back to the top. Clips that stay slide to their new places and the ones that leave shrink away (with Animations on). If the date has nothing for that game, you land on the nearest one, with a short note.",
  },
  {
    version: "0.1.258",
    title: "Custom themes, and 2× on the playhead",
    tag: "new",
    date: "2026-12-19T01:09:24Z",
    notes: "Settings > Look has a Custom theme box: paste your own CSS, or use Copy prompt for AI to have an AI make one. Import and export themes as .css files, and hold Shift while Hindsight starts to open it without the theme. Picking a game in Clips fades the others so it stands out. Holding the picture for 2× now shows the badge on the timeline's playhead, and on full screen's seek bar. The Show me buttons in What's new are centered.",
  },
  {
    version: "0.1.257",
    title: "Clips that don't repeat, and Siege operators ready",
    tag: "new",
    date: "2026-12-18T13:29:06Z",
    notes: "Saving again soon after a clip only keeps what's new, starting where the last clip ended; within 10 seconds the last clip gets longer instead. Auto clips work the same way, and the new clip's card says which one it continues. Turn it off in Settings > Recording. Siege operator pictures now download ahead of time, so a clip's lobby shows them right away. What's new is tidier on wide windows.",
  },
  {
    version: "0.1.256",
    title: "Siege scoreboard: score, rounds and K/D",
    tag: "new",
    date: "2026-12-18T07:36:56Z",
    notes: "Siege clips show the match score, a strip of rounds (won or lost), each player's operator in every round, who died each round, and kills and deaths for the whole match, read from Siege's match replays. While a game is open, a clip's match is looked up once the game closes, instead of saying no match was found.",
  },
  {
    version: "0.1.255",
    title: "Studio fixes: speed menu and long folder names",
    tag: "fixed",
    date: "2026-12-17T19:13:21Z",
    notes: "The speed menu over a part near the end of a clip stays on screen, so Normal can be picked again. Long folder and collection names in the Studio are cut with an ellipsis instead of running past the panel.",
  },
  {
    version: "0.1.254",
    title: "Folder and collections in the Studio",
    tag: "improved",
    date: "2026-12-17T15:57:26Z",
    notes: "The Studio's File section shows the clip's folder and collections: click the folder to move the clip, or add and remove collections, with a check first. Show in Explorer, Report a problem and Delete stay in view; Compress, Export H.264, Change to .mp4 and Audio only are under More options, each with a line on when to use it.",
  },
  {
    version: "0.1.253",
    title: "Setup guide, and Valorant alts found automatically",
    tag: "new",
    date: "2026-12-17T07:31:22Z",
    notes: "New installs open with a short setup guide. Valorant clips played on an alt now find their match: Hindsight reads which account and server played from Valorant itself, so the Riot ID and region fields are gone. The Streamers settings page is now a simple setup list.",
  },
  {
    version: "0.1.252",
    title: "Possible streamers, and pick the right one",
    tag: "improved",
    date: "2026-12-17T01:13:23Z",
    notes: "Weak streamer guesses now show as Possible instead of being hidden. When several channels could be the same player, +N more lists them so you can pick the right one with It's them, which links that player for every clip.",
  },
  {
    version: "0.1.251",
    title: "Smarter streamer guesses, and names that fit",
    tag: "improved",
    date: "2026-12-17T00:40:00Z",
    notes: "Streamer guesses are smarter: a guess must stream in a language players on your Valorant server use, and short names no longer match channels that only start with them. The streamer line under a player is one compact row, and player names fit in the leaderboard. New setting to open clips with the Studio's tools showing. Collections explains itself more clearly.",
  },
  {
    version: "0.1.250",
    title: "Collections, and a cleaner match leaderboard",
    tag: "new",
    date: "2026-12-16T15:46:25Z",
    notes: "Collections: group clips on a new page without copying them, so they use no extra space. Add clips from a clip's menu or by selecting them. The match leaderboard is cleaner, with agent and champion icons, ACS and headshot % for Valorant and CS for League. A shown spoiler hides again when your cursor leaves it.",
  },
  {
    version: "0.1.249",
    title: "No file path when pointing at a clip",
    tag: "fixed",
    date: "2026-12-16T14:17:09Z",
    notes: "Pointing at a clip in On this day, the Studio's clip picker or a duplicate pair in Cleanup no longer shows its file path over the picture. Show in Explorer in a clip's menu still finds the file.",
  },
  {
    version: "0.1.248",
    title: "What's new shows what to try, and an easier way back in Settings",
    tag: "new",
    date: "2026-12-15T21:13:15Z",
    notes: "What's new is always one click away in Notifications: the newest things to try, each with a Show me button that opens Settings at that exact setting and makes it glow, a line of what's being worked on, and past updates where each change is ticked and a fix that didn't hold is crossed out with the version that really fixed it. Inside a Settings section like Auto clips, the tabs stay at the top and a row shows where you are with a clear way back; Esc and your mouse's back button work too. Pointing at a clip no longer shows its file path over the picture. When Hindsight updates itself, the installer now says Updating instead of Installing.",
  },
  {
    version: "0.1.247",
    title: "Clips open with their picture, and one border at a time",
    tag: "new",
    date: "2026-12-15T19:33:16Z",
    notes: "Opening a clip in the Studio shows its first frame instead of a black screen. A selected clip now has one border instead of two, the New game window's name box shows no border while you type, and other text boxes show one ring instead of two.",
  },
  {
    version: "0.1.246",
    title: "MP3s in the Studio, apps on their own tracks, and HDR screens",
    tag: "new",
    features: [
      { icon: "tracks", color: "#7b61ff", title: "Apps on their own tracks", text: "While you play, the game, your music and your browser each get a track you can turn up or down.", setting: { place: "sound", label: "Split apps onto their own tracks", where: "Settings › Sound" }, button: "Show me" },
      { icon: "music", color: "#2f86e6", title: "MP3s in the Studio", text: "Trim, cut and fade an MP3: Open any video, then Edit in Studio from its menu.", go: "clips", button: "Open Clips" },
      { icon: "screen", color: "#e08e1a", title: "HDR screens", text: "Clips look like your screen instead of washed out. Nothing to turn on: it works when Windows HDR is on." },
    ],
    items: [
      { text: "MP3s open in the Studio: trim, cut, volume and fades." },
      { text: "Pointing at a clip fades every other clip on the page." },
      { text: "Split apps onto their own tracks (Settings › Sound, NVIDIA only for now)." },
      { text: "Screens with Windows HDR on are recorded in normal colours." },
    ],
    date: "2026-12-15T17:27:16Z",
    notes: "MP3s you open with Open any video can now be edited in the Studio: trim them, cut parts out, change the volume and fades, and save a new MP3 or replace the original. Pointing at a clip now fades every other clip on the page, not just that day's. New in Settings → Recording → Audio: Split apps onto their own tracks puts the game, your music, your browser and other apps on tracks of their own while you play, so you can turn each one up or down in the Studio (NVIDIA only for now, off until you turn it on). Screens with Windows HDR on are now recorded in normal colours instead of washed out. The website has new, sharper screenshots and a Setup guides page for keys and sign-ins.",
  },
  {
    version: "0.1.245",
    title: "One clean edge on the clip you point at",
    tag: "new",
    date: "2026-12-15T15:38:44Z",
    notes: "Pointing at a clip now shows just the blue edge that runs round its picture: the old outer ring is gone, and the clip's name no longer turns blue. To trim and Damaged always show a short note at the top on what they can and can't tell, even when the list is empty.",
  },
  {
    version: "0.1.244",
    title: "Your own save sound, Kick streamers, MP3s, and a smoother library",
    tag: "new",
    features: [
      { icon: "sound", color: "#e24b4a", title: "Your own save sound", text: "Pick a sound for saved clips, or upload up to 2 seconds of your own.", setting: { place: "recording", label: "Play a sound when a clip is saved", where: "Settings › Recording" }, button: "Show me" },
      { icon: "stream", color: "#53fc18", title: "Kick streamers", text: "Players streaming on Kick get a button to their broadcast at that moment.", setting: { place: "streamers", label: "Check Kick too", where: "Settings › Connections › Streamers" }, button: "Show me" },
    ],
    date: "2026-12-15T15:25:04Z",
    notes: "New save sound, Warp blink, and you can upload your own: pick any sound or video file and choose up to 2 seconds of it, like a soundboard (Settings, Recording, more options). Clicking Play quickly now plays every time. Streamers: players streaming the same game on Kick show too, with a button to that moment. Open any video now opens MP3s. Library: a blue edge runs around a clip from where your mouse comes in, an easier game picker with an All games grid, a clearer New game window, and On this day can come back after Hide for today. To trim and Damaged explain what they can and can't tell, and Heal is now Cut out the damage. The first clip you open shows that renaming it doesn't change its file name. Auto clip cards no longer flash all over when you come back to them.",
  },
  {
    version: "0.1.243",
    title: "Pick your save sound, kills on auto clip cards, and your song in games on Discord",
    tag: "new",
    date: "2026-12-15T06:26:33Z",
    notes: "New: pick the sound Hindsight makes when it saves a clip, from 11, in Settings under Recording, more options. Three-note rise is the new default; pick Chime for the old one. Auto clip cards show each kill as a numbered red pin, with a kill count. With your Discord status and songs both on, the game card shows the song you are listening to, its cover, and a timer that counts through the song.",
  },
  {
    version: "0.1.242",
    title: "Kills on the timeline of auto clips",
    tag: "new",
    date: "2026-12-15T02:53:52Z",
    notes: "New: auto clips show their kills in the Studio. Each kill is a numbered pin on the timeline, a red band covers the fight, and Kill 1, Kill 2 and so on buttons jump to a second before each one. A clip you keep keeps its kills too (from this version on); a trimmed copy doesn't show them.",
  },
  {
    version: "0.1.241",
    title: "The timeline keeps up with your mouse",
    tag: "fixed",
    date: "2026-12-14T15:38:14Z",
    notes: "Fixed: the Studio timeline was laggy. The picture over it and the video now follow your mouse as you move and drag, and the full-quality picture comes back where you stop. Hindsight makes small frames of a clip in the background a moment after you open it, never while a game is in front. In clips over 3 minutes dragging moves in one-second steps, and recordings over 10 minutes work as before.",
  },
  {
    version: "0.1.240",
    title: "Auto clips open in the Studio",
    tag: "new",
    date: "2026-12-14T14:52:24Z",
    notes: "New: auto clips open in the Studio, with Keep and Delete at the top. Saving, exporting or sharing one keeps it too. Clips you keep, and clips you save while Hindsight is on screen, fly into Clips in the sidebar. Fixed: after merging two folders of the same game, it stayed in the window as if nothing had happened. Faster: the window no longer freezes for a moment each time you switch back to Hindsight with a big library, and a new clip shows up sooner.",
  },
  {
    version: "0.1.239",
    title: "No more freezing when you move over the timeline",
    tag: "fixed",
    items: [
      { text: "Moving your mouse over the timeline no longer freezes the clip.", reallyFixedIn: "0.1.241" },
      { text: "The small preview picture keeps up with your mouse better.", reallyFixedIn: "0.1.241" },
    ],
    date: "2026-12-14T14:21:35Z",
    notes: "Fixed: moving your mouse over the timeline made the clip you were watching freeze for a moment. The small preview picture there also keeps up with your mouse better now.",
  },
  {
    version: "0.1.238",
    title: "Clips play with a game open in the background",
    tag: "fixed",
    date: "2026-12-14T13:52:07Z",
    notes: "Fixed: clips did not play when you pointed at them if a game was open behind Hindsight, even just the League client. Now they only stay still while the game is the window in front.",
  },
  {
    version: "0.1.237",
    title: "Clips play when you point at them",
    tag: "improved",
    date: "2026-12-14T12:36:45Z",
    notes: "Rest your mouse on a clip and it plays in its picture, without sound. It waits while a game is open, and you can turn it off in Settings, Look. Taking a tag off a clip, or deleting a tag, now asks first. Fixed: an opened clip looked rough until you pressed play, and clip pictures went soft for a moment when you pointed at them.",
  },
  {
    version: "0.1.236",
    title: "A simple menu for clips",
    tag: "improved",
    date: "2026-12-14T11:57:28Z",
    notes: "Point at a clip and a button with three dots shows in its corner. Click it for a normal menu: Show in Explorer, Share, Mark as spoiler, Tags and Delete, all by name at every clip size that has buttons. It replaces the bionic arm, and the switch for the arm is gone from Settings.",
  },
  {
    version: "0.1.235",
    title: "The yellow border should now be rare",
    tag: "fixed",
    date: "2026-12-14T10:45:27Z",
    notes: "The yellow border around the screen should now be rare. It comes from the backup way of recording, which some PCs show a border for. When a game stops sending new pictures, Hindsight first repairs its normal recording, which never has a border, and only uses the backup if that does not help. About a minute after you close the game it goes back to normal by itself, and your replay buffer carries over.",
  },
  {
    version: "0.1.234",
    title: "A bionic arm for clip buttons, and a yellow border fix",
    tag: "improved",
    date: "2026-12-14T08:43:02Z",
    notes: "Rest your mouse on a clip and a bionic arm brings out its buttons. Turn it off in Settings, Look, Bionic arm on clips. Fixed: a yellow border could appear around the screen and stay there, after a music app like Apple Music was open full screen. On your Discord music status, a song without a cover shows the artist picture when Find album covers online is on, and a song on repeat keeps its progress bar in Feishin. New switch, off until you turn it on: upload covers that are not online. It puts the cover picture on Litterbox for 3 days, where anyone with its link can open it.",
  },
  {
    version: "0.1.233",
    title: "Open songs from your Discord status, with faster covers",
    tag: "improved",
    date: "2026-12-14T05:11:24Z",
    notes: "On your Discord music status, the album cover now comes up together with the song, and a new song shows up sooner. Click the song to open it: its page on Apple Music or Deezer, or a search in services like Spotify. Feishin gets a progress bar. Covers, the progress bar for Feishin, and links for Apple Music, Deezer and Feishin need Find album covers online turned on, in Settings, Connections, Discord.",
  },
  {
    version: "0.1.232",
    title: "Pick the clip on your Discord status, and album covers",
    tag: "improved",
    date: "2026-12-14T04:39:22Z",
    notes: "Your Discord status in a game no longer links your newest shared clip by itself. Choose a clip to show in Settings, Connections, Discord, or with Show on Discord next to its link. Until you choose, no clip is linked. Feishin songs now show without changing any setting in Feishin. New switch, off until you turn it on: find album covers online for the song you are listening to. It sends the song name and artist to Apple Music and Deezer.",
  },
  {
    version: "0.1.231",
    title: "Hide the Hindsight logo on your music status",
    tag: "improved",
    date: "2026-12-14T04:03:44Z",
    notes: "Choose how much of Hindsight shows on your Discord music status: the logo and button, only the button, or nothing. The choice is under Show what you are listening to on Discord, in Settings, Connections, Discord. Your status in a game stays as it was.",
  },
  {
    version: "0.1.230",
    title: "Listening status works with Feishin",
    tag: "improved",
    date: "2026-12-14T03:49:18Z",
    notes: "Show what you are listening to on Discord now works with Feishin too. In Feishin, turn on Enable media session and use its Web Audio player, so it tells Windows what is playing. The switch is in Settings, Connections, Discord, and it is off until you turn it on.",
  },
  {
    version: "0.1.229",
    title: "Show what you are listening to",
    tag: "new",
    date: "2026-12-14T03:22:10Z",
    notes: "New: show what you are listening to on Discord. Turn it on in Settings, Connections, Discord, and when you are not in a game your profile shows the music app, the song, the artist and where in the song you are. It works with Spotify, Apple Music, TIDAL, Qobuz, Deezer, Amazon Music and other music apps, never normal browser tabs, and it is off until you turn it on. If you already linked Spotify to Discord, a song can show twice. Game folders with a nickname are matched too: Tarkov and Escape From Tarkov are now offered as one game, and nothing is merged until you say so.",
  },
  {
    version: "0.1.228",
    title: "Checks that clips show your game",
    tag: "fixed",
    date: "2026-12-14T01:04:00Z",
    notes: "A clip could show whatever was on the screen before a game, such as Discord, instead of the game. Hindsight now checks that it is recording the game while one fills your screen, and changes how it captures if it is not. Diagnostics tell much more: a history of the screen capture, what went into each clip, whether its picture moves, and your sound, hotkeys and storage. The tray panel is no longer cut off, and choosing a recording area has a softer, clearer preview.",
  },
  {
    version: "0.1.227",
    title: "Simpler settings, and a new look: Night",
    tag: "improved",
    date: "2026-12-13T16:14:13Z",
    notes: "Settings is much simpler. There are six tabs along the top, and each one shows only the everyday options. The rest open from more options at the bottom, explanations open from a small ? next to a setting, and bigger features like Auto clips, NAS and Discord have their own page. Nothing was removed, your choices carry over, and search finds everything. There is also a new default look, Night, with Ink and Ember beside it. If you picked a theme or accent yourself, it stays; every older theme is in Settings, Look, under more options.",
  },
  {
    version: "0.1.226",
    title: "Auto clips for League of Legends",
    tag: "new",
    date: "2026-12-13T15:23:45Z",
    notes: "New: auto clips for League of Legends. Turn it on in Settings, Capturing, and Hindsight saves your kills by itself from your replay buffer. Kills close together become one clip, named for what happened, like Triple kill. They wait on the new Auto clips page: keep the good ones and they move to Clips, and the rest go to the Recycle Bin after 7 days. You choose what counts, from every kill to only aces and pentas. It is off until you turn it on, and League itself says when you got a kill, so nothing watches your screen.",
  },
  {
    version: "0.1.225",
    title: "No more yellow border",
    tag: "fixed",
    date: "2026-12-13T12:15:26Z",
    notes: "No more yellow border around your screen: Hindsight now captures the screen the same way OBS does by default, which Windows draws no border for. There is also no capture engine to choose any more: Hindsight picks the right one for your PC by itself. Recording a single app window, or a screen that is turned on its side, still uses the old way. Diagnostics now say how the screen is captured.",
  },
  {
    version: "0.1.224",
    title: "Clip checks wait until you are away",
    tag: "improved",
    date: "2026-12-13T06:27:28Z",
    notes: "Even lighter while you use your PC. Checking clips for damage, trims and the same clip under another name now waits until you have not used the PC for 5 minutes, and stops when you are back. Other background work is held to about 5 percent of your processor. Want it done now? Press Run cleanup check in Cleanup, or Check now in Settings under Where clips go: you can see how far it is and stop it any time.",
  },
  {
    version: "0.1.223",
    title: "Much lighter on your processor",
    tag: "fixed",
    date: "2026-12-13T03:37:02Z",
    notes: "Hindsight is much lighter on your processor. The work it does in the background (thumbnails, checking clips, finding duplicates and trimmed clips) now runs one clip at a time, is held to about one processor core, and holds off while your PC is busy. With a big library it used to run several at once. In Studio, Cut out and Speed up now show while the video plays too. Longer pop-up messages wrap instead of being cut off.",
  },
  {
    version: "0.1.222",
    title: "Names under your clips",
    tag: "improved",
    date: "2026-12-12T12:32:16Z",
    notes: "Clips are easier to read. The name, time and size now sit under each picture instead of over it. Point at a clip and its buttons show in one solid row across the top, with a clear label for the one you are on. Tiny clips still show the name only when you point at them.",
  },
  {
    version: "0.1.221",
    title: "On this day deals its clips",
    tag: "improved",
    date: "2026-12-12T07:29:58Z",
    notes: "On this day has a new opening: click a day and its clips fly out of the stack and land in their places. Closing sends them back. If you have animations turned off, it opens instantly.",
  },
  {
    version: "0.1.220",
    title: "Compare copies side by side",
    tag: "improved",
    date: "2026-12-12T06:07:28Z",
    notes: "Cleanup shows duplicates and already trimmed clips side by side, with pictures, length, resolution and size, so you can see which copy to keep. For trims, a bar shows which part of the original you kept. Keep both on duplicates is now remembered. Kept clips moved from the sidebar to the bottom of Cleanup.",
  },
  {
    version: "0.1.219",
    title: "The yellow screen outline",
    tag: "fixed",
    date: "2026-12-12T05:25:10Z",
    notes: "Hindsight now asks Windows 11 for permission to capture without the yellow outline around your screen. If Windows says no, the reason shows up in Settings, About, Run diagnostics.",
  },
  {
    version: "0.1.218",
    title: "Simpler clip names in Studio",
    tag: "improved",
    date: "2026-12-12T00:04:44Z",
    notes: "Studio's header shows just the clip's name: click it to name the clip. The file itself isn't renamed from there anymore.",
  },
  {
    version: "0.1.217",
    title: "A calmer Library & NAS",
    tag: "improved",
    date: "2026-12-11T23:55:24Z",
    notes: "A calmer Library & NAS in Settings: three small groups, one line per setting, and More for the details. Background jobs now say what they're doing instead of Starting…. The Medal picker updates live as clips arrive, with bold ticks and filters (including Not imported yet). Free up space retries quietly when a clip is still open.",
  },
  {
    version: "0.1.216",
    title: "Medal imports and the NAS",
    tag: "fixed",
    date: "2026-12-11T22:41:36Z",
    notes: "Medal clips you already imported stay marked as imported after Free up space moves them to your NAS, so they aren't offered (or downloaded) again.",
  },
  {
    version: "0.1.215",
    title: "Clip titles",
    tag: "new",
    date: "2026-12-11T22:25:49Z",
    notes: "Give clips a title without renaming the file: click the name in Studio. Cards show the title first, and search finds it. Medal imports bring Medal's titles along, and an import cut short can be resumed from Settings. If Windows blocks an update, you can now run the installer yourself or get it from the download page. Apps like Apple Music get their logo on Discord.",
  },
  {
    version: "0.1.214",
    title: "Medal sign-in waits for you",
    tag: "fixed",
    date: "2026-12-11T21:21:22Z",
    notes: "Sign in to Medal waits for you to actually log in: it took Medal's temporary guest account for yours and failed with a 400 error. If it shows you signed out after updating, sign in once more.",
  },
  {
    version: "0.1.213",
    title: "Medal sign-in opens",
    tag: "fixed",
    date: "2026-12-11T12:02:07Z",
    notes: "Sign in to Medal opens again: it showed a WebView2 error instead of Medal's sign-in page.",
  },
  {
    version: "0.1.212",
    title: "Your clips from Medal",
    tag: "new",
    date: "2026-12-11T11:49:00Z",
    notes: "Bring your own clips in from Medal: in Settings, Where clips go, sign in to Medal on its own page and pick clips, unlisted and private ones too. They download one at a time without Medal's watermark, filed by game and dated when you recorded them. Thanks to Char on the About page.",
  },
  {
    version: "0.1.211",
    title: "Updates that download once, and logos for apps",
    tag: "improved",
    date: "2026-12-11T00:44:52Z",
    notes: "Updates download once: a downloaded update is kept in Hindsight's own updates folder and reused, and its installer runs from there instead of Windows' temp folder. Apps clipped full screen, like Apple Music, get their own logo, on Discord too.",
  },
  {
    version: "0.1.210",
    title: "Any shape, the whole picture",
    tag: "new",
    date: "2026-12-10T13:25:49Z",
    notes: "Change a clip's shape and keep the whole picture: in Studio's Crop, pick a shape (now with 4:5 and 21:9 too), then Fit · blur or Fit · bars. Studio shows it as it will save.",
  },
  {
    version: "0.1.209",
    title: "Old folders that really go, and a tidier Studio bar",
    tag: "fixed",
    date: "2026-12-10T13:10:17Z",
    notes: "Deleting an old recorder folder now tells you when another app (like Medal) still has files in it open, instead of saying it moved when it didn't. Studio's top bar fits smaller windows: every button keeps its words and the clip's name stays visible.",
  },
  {
    version: "0.1.208",
    title: "Tips you can't miss, and lighter playback in Studio",
    tag: "improved",
    date: "2026-12-10T12:37:51Z",
    notes: "Studio's tips are easier to notice: a dark card with a title, and a glowing ring around the button it points at. Playing a clip in Studio uses much less of your PC on high refresh rate screens.",
  },
  {
    version: "0.1.207",
    title: "A round badge in your Discord status",
    tag: "improved",
    date: "2026-12-10T11:32:33Z",
    notes: "The Hindsight badge in the corner of your Discord status is round now, instead of a boxy square.",
  },
  {
    version: "0.1.206",
    title: "Hotkeys that play nice, any replay length",
    tag: "new",
    date: "2026-12-10T10:56:37Z",
    notes: "Home, End, Page Up and other keys you don't type with can be a hotkey on their own, and still reach the app you're in. Settings warns when another running app uses the same hotkey, and a Test button checks your hotkey reaches Hindsight. The replay length can be any length from 5 seconds to 30 minutes (Custom…), and Frame rate explains each choice with its file size. Thanks to Spencer on the About page.",
  },
  {
    version: "0.1.205",
    title: "Game logos in your Discord status",
    tag: "fixed",
    date: "2026-12-10T03:46:52Z",
    notes: "Your Discord status now shows the game's own logo for games that aren't on Steam, like League of Legends and VALORANT, using the icon Discord itself has for them.",
  },
  {
    version: "0.1.204",
    title: "A new Discord status while you play",
    tag: "new",
    date: "2026-12-10T03:00:47Z",
    notes: "Your Discord status, like the big clipping apps: while you play it reads \"Rocket League with Hindsight\", with the game's logo big and Hindsight's in the corner, your clips this session, and a \"Watch my last clip\" button for the newest clip you shared.",
  },
  {
    version: "0.1.203",
    title: "League players open on op.gg",
    tag: "new",
    date: "2026-12-10T01:17:56Z",
    notes: "League of Legends: set your region in Settings → Streamers, and the player names in a League clip's details open their op.gg page.",
  },
  {
    version: "0.1.202",
    title: "Streamers in League of Legends",
    tag: "new",
    date: "2026-12-10T00:49:57Z",
    notes: "Streamers now works in League of Legends. While you play, Hindsight notes who is in your game from League's own data on this PC; a League clip then shows both teams with champions and K/D/A, and who was streaming, with a link to their broadcast at that moment. No Riot ID or key needed. Turn it on in Settings → Streamers.",
  },
  {
    version: "0.1.201",
    title: "Make a Short, and smooth scrolling in big libraries",
    tag: "new",
    date: "2026-12-10T00:14:02Z",
    notes: "Make a Short in Studio: a vertical 9:16 copy for YouTube Shorts, TikTok and Reels, saved next to the clip. Crop it (drag to move the frame), fit the whole picture over a blurred fill, or put your facecam on top of the game, from your trim or the whole clip, with an optional title at the top. Scrolling the library is much smoother, even with thousands of clips and when dragging the scrollbar.",
  },
  {
    version: "0.1.200",
    title: "True black keeps its outline while you scroll",
    tag: "fixed",
    date: "2026-12-09T21:37:27Z",
    notes: "True black: the thin outline on the left of the page no longer stops behind the title, game chips and Filters that stay at the top while you scroll the library.",
  },
  {
    version: "0.1.199",
    title: "Split from the playhead, and a menu for each part",
    tag: "improved",
    date: "2026-12-09T21:18:54Z",
    notes: "Studio: splitting is easier to find. A scissors button rides on the playhead: click it to split there. Click a part and a small menu right above it lets you cut it out or speed it up. Speeding up now goes 2x to 16x depending on how long the part is (you can pick another), instead of squeezing every part into about 1.5 s, and a sped-up part can be muted. Splitting, cutting out and speeding up each have their own animation, which plays even with Windows animations off. Crop, Split, Start and End keep their labels at any window size, and the frame preview no longer covers the part menu. OLED black is now True black: every surface is pure black.",
  },
  {
    version: "0.1.198",
    title: "Filters opens where you are",
    tag: "fixed",
    date: "2026-12-09T09:40:46Z",
    notes: "Clips: Filters opens right under the bar wherever you are in the library, instead of only at the top of the page.",
  },
  {
    version: "0.1.197",
    title: "Smooth scrolling and a faster start",
    tag: "improved",
    date: "2026-12-09T09:21:28Z",
    notes: "Scrolling glides with the mouse wheel, like in a browser, even when Windows has its animations off (not when Animations is Off in Settings). Hindsight opens faster: Studio, Montage and Settings load in the background just after start. Internal locks recover after an error instead of failing from then on.",
  },
  {
    version: "0.1.196",
    title: "MP3s you save show in Clips",
    tag: "improved",
    date: "2026-12-09T06:37:02Z",
    notes: "Clips: MP3s you save with Studio's Audio only (MP3) now show on the Clips page, right after the clip they came from. Click one to play it right on the card; Show in Explorer and Delete are on it too. They stay out of To trim, Cleanup and selections.",
  },
  {
    version: "0.1.195",
    title: "Tags in Filters; a calmer Notifications",
    tag: "improved",
    date: "2026-12-09T02:10:42Z",
    notes: "Clips: tags are now in Filters, next to Where, Date and Size; a tag you picked shows as a small pill to clear it. Notifications: no more filter buttons, just the feed, with an update you haven't read as one card on top that opens What's new.",
  },
  {
    version: "0.1.194",
    title: "Tracker links in the lobby; Discord logos for new games",
    tag: "improved",
    date: "2026-12-09T01:59:51Z",
    notes: "Streamers: click a name in a clip's lobby to open that player's stats, on tracker.gg for Valorant and R6 Tracker for Siege. Discord status: a game you haven't clipped yet (like Marathon) gets its logo badge too, looked up when you switch away from the game.",
  },
  {
    version: "0.1.193",
    title: "Agent icons in the lobby, and your game on Discord",
    tag: "new",
    date: "2026-12-09T01:19:55Z",
    notes: "Streamers: the lobby shows each player's agent (Valorant) or operator (Siege) icon, downloaded once and kept on your PC. Discord status: while you clip a game, its logo sits in the corner of Hindsight's, for games whose logo came from Steam or the game's website.",
  },
  {
    version: "0.1.192",
    title: "See the whole lobby in a clip",
    tag: "new",
    date: "2026-12-09T00:51:24Z",
    notes: "Streamers: a clip now shows its whole lobby, by team: everyone's name and agent (or Siege operator), with Valorant's tags, kills/deaths/assists and the score, and the streamers marked with a link to their view. Click a name to copy it. It works without Twitch too. Clips: the date bubble on the scroll bar is no longer hidden under the Ctrl+click tip.",
  },
  {
    version: "0.1.191",
    title: "Streamers in Rainbow Six Siege, and under other names",
    tag: "new",
    date: "2026-12-09T00:26:25Z",
    notes: "Streamers: Rainbow Six Siege works too, from the match replays Siege saves on your PC (turn on Match Replay in Siege). Streamers whose game name isn't their Twitch name are found more often: TTV and spelling taken out, or a similar channel streaming that game at that moment (marked Likely, with a button to say it's not them). Anyone it misses you can link to their channel once, for every clip, and see or remove those links in Settings, Streamers. Older Siege clips can only be checked while Siege still has their replay, and kill times are Valorant only.",
  },
  {
    version: "0.1.190",
    title: "Notifications is an activity feed; smoother fast scrolling",
    tag: "new",
    date: "2026-12-08T11:11:07Z",
    notes: "Notifications is now an activity feed: clips you saved (with their picture, click to open), what the NAS did and app updates, a heading per day, with anything that needs you pinned on top. Filters for Clips, NAS, App and What's new. Clips: no gap above the pinned bar, and fast scrolling through a big library stutters less (cards flying past no longer ask for their thumbnails).",
  },
  {
    version: "0.1.189",
    title: "The clips bar stays as you scroll; What's new timeline",
    tag: "new",
    date: "2026-12-08T10:44:23Z",
    notes: "Clips: the bar at the top (search, view, clip size, filters, sort) now stays as you scroll, slimmer, with the game row under it. Clip size is now a - Medium + control. What's new is a new tab in Notifications: every version on a line with a New, Improved or Fixed tag, unread ones marked, click one for its notes. Smoother scrolling in big libraries. Discord status: clicking its text or logo opens the Hindsight website.",
  },
  {
    version: "0.1.188",
    title: "Clip sizes glide into place, and no lag typing in Settings",
    tag: "improved",
    date: "2026-12-08T10:15:22Z",
    notes: "No more lag typing in Settings (like your Riot ID) or changing the clip size: a setting change no longer reloads your whole clip library. Changing the clip size (Ctrl + and Ctrl -, or the slider) now glides the clips to their new size, and the clip at the top of the view stays put.",
  },
  {
    version: "0.1.187",
    title: "Discord status is on unless you turn it off",
    tag: "improved",
    date: "2026-12-08T10:07:43Z",
    notes: "Discord status is now on unless you turn it off (Settings → Sharing → Discord status). It needs the Discord app open on this PC.",
  },
  {
    version: "0.1.186",
    title: "Discord status while browsing; Mark a moment hotkey removed",
    tag: "improved",
    date: "2026-12-08T09:59:10Z",
    notes: "Discord status: it now also shows Browsing clips while Hindsight is open (before, it only showed in a game or the Studio). Settings: the Mark a moment hotkey is gone from General (it stays only if you already set one, so you can clear it).",
  },
  {
    version: "0.1.185",
    title: "Discord status: show what you're clipping on your profile",
    tag: "new",
    date: "2026-12-08T09:46:08Z",
    notes: "Discord status (new, Settings → Sharing, off by default): your Discord profile shows what you are clipping. While you play it says Clipping (your game) with the clips you saved this session and a timer, in the Studio it says Editing clips, and friends get a Get Hindsight button. It goes through the Discord app on this PC; nothing is uploaded.",
  },
  {
    version: "0.1.184",
    title: "Streamers: who in your Valorant match was streaming, and their view",
    tag: "new",
    date: "2026-12-08T08:51:22Z",
    notes: "Streamers (new, Settings → Streamers, off by default): see which Twitch streamers were in your Valorant matches. Valorant clips get a purple badge with their name, and the editor's Details show In this match, with a button that opens their broadcast at that moment (at the kill, if you killed them or they killed you). Needs your Riot ID, a free HenrikDev API key and a Twitch sign-in; it looks things up after you close the game, never while you play. Also: no count next to Kept in the sidebar, and thanks to Wavvy and JERSON on the About page.",
  },
  {
    version: "0.1.183",
    title: "FLAC, OGG and Opus songs play in the montage preview",
    tag: "fixed",
    date: "2026-12-07T04:10:54Z",
    notes: "Montage: FLAC, OGG and Opus songs now play in the preview (they were silent there, though the exported montage had them).",
  },
  {
    version: "0.1.182",
    title: "Montages don't repeat footage; Ctrl + and Ctrl − change clip size",
    tag: "fixed",
    date: "2026-12-07T03:39:11Z",
    notes: "Montage: Make one for me no longer plays the same few seconds of a clip twice (two moments close together in one clip could overlap once fitted to the beat). Clip lists: Ctrl + and Ctrl − make clips bigger and smaller, and Ctrl 0 goes back to Medium.",
  },
  {
    version: "0.1.181",
    title: "Sharper thumbnails on big clips",
    tag: "improved",
    date: "2026-12-07T01:37:48Z",
    notes: "Clip lists: sharper thumbnails on big clips. At Large or Huge (or on a scaled display), a clip bigger than its usual thumbnail gets a sharper one, made when you scroll to it and swapped in once it is ready.",
  },
  {
    version: "0.1.180",
    title: "Clip size: from Tiny to Huge",
    tag: "new",
    date: "2026-12-06T23:23:08Z",
    notes: "Clip lists: choose how big clips are, from Tiny to Huge, with the slider above the clips or Clip size in Settings → Look. One size for every clip list; Medium (the size until now) is the default. Tiny is a wall of pictures with each clip's length, and its name when you point at it.",
  },
  {
    version: "0.1.179",
    date: "2026-12-06T22:43:38Z",
    notes: "Sharing: a new setting, If Catbox fails, upload to Litterbox instead (Settings → Sharing, off by default). When Catbox sends back no link or an empty file, or gives no answer, the clip goes to Litterbox and a notice says so, with a button to try Catbox again. Litterbox links run out after a while.",
  },
  {
    version: "0.1.178",
    date: "2026-12-06T09:18:07Z",
    notes: "Montage: Make one for me can cut to the beat of your song. Pick every bar or every 2 bars, and start the song where it gets loud. Every clip is trimmed so its cut lands on the beat, and its big moment lands on a beat where it can. You see the result before it's used. In the editor, the song shows its beats, each join shows whether it's on the beat, trimming snaps to the nearest beat (hold Alt not to), and you can nudge the BPM.\n\nThe beat is Hindsight's guess: listen through once.",
  },
  {
    version: "0.1.177",
    date: "2026-12-06T05:30:28Z",
    notes: "Fixes capture freezing every few seconds on some AMD PCs: when Windows takes the screen away from Hindsight's grabber, it switches to Windows Graphics Capture, so no footage is lost.",
  },
  {
    version: "0.1.176",
    date: "2026-12-06T04:48:09Z",
    notes: "Montage: Find highlights now listens for gunfire, explosions, loud voice chat and the moments you saved, then lets you tick the ones to keep. New Make one for me builds a montage from your best moments of a game, today or this week. New Mark a moment hotkey in Settings tags the spot for the next clip you save.",
  },
  {
    version: "0.1.175",
    date: "2026-12-06T03:32:11Z",
    notes: "Clips save again when Windows' ransomware protection (Controlled folder access) is on: before, saving from a replay buffer kept in memory could fail with \"The system cannot find the file specified\". A trim that failed once no longer fails every time after with \"File exists\". If Windows still blocks it, an Allow Hindsight button asks Windows once (you confirm its prompt) and adds Hindsight to the allowed list, so your clips stay where they are. Thanks to vorzapz for the report.",
  },
  {
    version: "0.1.174",
    date: "2026-12-06T02:30:07Z",
    notes: "Montage's Find highlights no longer stops with an \"Unterminated string\" error on busy screens like Escape From Tarkov's. A frame the AI can't read is skipped and the rest of the clip is still checked.",
  },
  {
    version: "0.1.173",
    date: "2026-12-05T23:21:26Z",
    notes: "Live is now off until you turn it on in Settings, then Stream. If you had already set up streaming, it stays on. Previews now pause while any game is open, even one behind Hindsight like League of Legends. Press Show anyway to see the preview, or turn off Pause previews while a game is open in Settings, then Capturing.",
  },
  {
    version: "0.1.172",
    date: "2026-12-05T00:25:24Z",
    notes: "Sidebar icons now have no colour by default, matching the text. To change it, open Settings, then Look, then Sidebar icons: Coloured, Tiles or Accent.",
  },
  {
    version: "0.1.171",
    date: "2026-12-04T22:12:31Z",
    notes: "If Windows won't let an update install (Smart App Control blocks apps that aren't code-signed), Hindsight no longer keeps closing and reopening to try again, and it keeps recording. Notifications says what happened and how to fix it.",
  },
  {
    version: "0.1.169",
    date: "2026-12-03T22:07:55Z",
    notes: "If Windows' Controlled folder access (ransomware protection) stops a clip from saving, Hindsight now says so and how to allow it, instead of showing a 'No such file or directory' error. And when the screen capture freezes and restarts, the log now records why.",
  },
  {
    version: "0.1.168",
    date: "2026-12-03T07:54:14Z",
    features: [
      { icon: "keys", color: "#2f86e6", title: "Shortcut keys in Studio", text: "Each editing button shows its key, and Ctrl+S saves your trim." },
    ],
    notes: "What's new now shows new features as cards, each with a short description and a button that takes you there. Studio's buttons show their keyboard shortcuts (Crop C, Split S, Cut Del, Start I, End O, Tags G), and Ctrl+S saves a trim.",
  },
  {
    version: "0.1.167",
    date: "2026-12-03T07:50:00Z",
    features: [
      { icon: "live", color: "#9146ff", title: "Go live", text: "Stream to Twitch, YouTube or Kick from the same capture, while clips keep working.", go: "live", button: "Set it up" },
      { icon: "intro", color: "#4cc2ff", title: "Start-up animation", text: "A short intro when Hindsight opens its window (not from the tray)." },
    ],
    notes: "Live streaming: stream to Twitch, YouTube, Kick or any RTMP server from the new Live page, the status bar or Alt+F8. It uses the same screen capture as the replay buffer, with a second encode on your graphics card, so clips and recordings keep working while you're live. Set it up once (platform, stream key kept encrypted on this PC, quality, bitrate, encoder) and test the connection first; the Live page shows bitrate, dropped frames and connection health, and a dropped connection reconnects on its own. Nothing is injected into games, so it's safe with Vanguard and other anti-cheats. Needs the default capture engine and an NVIDIA card. Also new: a short start-up animation when Hindsight opens its window.",
  },
  {
    version: "0.1.166",
    date: "2026-12-03T07:06:36Z",
    features: [
      { icon: "tag", color: "#e24b4a", title: "Tags", text: "Tag clips like Aim or Funny moments, each with a colour, and show only those.", go: "clips", button: "Try it" },
      { icon: "kept", color: "#6b7a90", title: "Kept", text: "Every clip you kept whole or kept in Cleanup, in one place.", go: "cleanup", button: "Open Cleanup" },
      { icon: "trim", color: "#e08e1a", title: "Smarter To trim", text: "Finds untrimmed saves from other recorders, like 85-second ones.", go: "totrim", button: "See To trim" },
    ],
    notes: "Tags: tag clips (Aim, Good shot, Funny moments…) with a colour each, from a clip's tag button, several selected clips, or Studio (G). Tagged clips show coloured dots, and the tag chips over each list show only those clips. New Kept page (under Notifications): every clip you kept whole or kept in Cleanup, with a way to send it back. Running the cleanup check no longer brings kept clips back.",
  },
  {
    version: "0.1.165",
    date: "2026-12-03T06:58:55Z",
    notes: "To trim finds clips saved from another app's replay buffer (a length many clips share, like 85 seconds) that it used to take for trims. And shrinking or converting a clip, or changing only its sound, no longer takes it off To trim: only cutting does.",
  },
  {
    version: "0.1.164",
    date: "2026-12-03T06:53:11Z",
    notes: "Very small videos (like a 64×114 clip) can be trimmed again: when the graphics card can't encode a video that small, Hindsight uses the CPU instead of doing nothing.",
  },
  {
    version: "0.1.163",
    date: "2026-12-03T05:04:35Z",
    notes: "Trimming keeps counting smoothly on clips Hindsight didn't record, where the quick trim falls back to a full re-encode: before, the bar sat near the end for all of it. The last stretch on the NAS counts on more steadily too.",
  },
  {
    version: "0.1.162",
    date: "2026-12-03T02:43:49Z",
    notes: "A trim saved on the NAS keeps its clip's date instead of showing up under Today: Hindsight now waits while the NAS app is reading the new file.",
  },
  {
    version: "0.1.161",
    date: "2026-12-03T02:21:53Z",
    notes: "Trimming no longer sits at 99%: it keeps counting while the file is checked and put in place, then runs to 100%. Shrink and heal count up smoothly too.",
  },
  {
    version: "0.1.160",
    date: "2026-12-03T02:09:52Z",
    notes: "Trimming counts up smoothly from 0 to 100 instead of jumping. The counts on the sidebar's icons are readable again. An update also waits while the window has any save going, not only while ffmpeg runs.",
  },
  {
    version: "0.1.159",
    date: "2026-12-03T00:46:28Z",
    notes: "The sidebar has coloured tiles behind each icon, like Settings. An update never installs while a trim is saving: Restart to update waits for it, then restarts.",
  },
  {
    version: "0.1.158",
    date: "2026-12-02T22:35:12Z",
    notes: "While an update downloads, Settings → Updates shows a progress bar with how many MB have come in and the percentage, counting up smoothly.",
  },
  {
    version: "0.1.157",
    date: "2026-12-02T21:54:55Z",
    notes: "Hindsight now checks that a Catbox or Litterbox link really plays your clip before copying it. When Catbox is having trouble and hands back a link to an empty file, you're told so, with a button to try another host, instead of getting a dead link. If Catbox sends back no link at all, it tries once more by itself.",
  },
  {
    version: "0.1.156",
    date: "2026-12-02T11:22:25Z",
    notes: "Sharing a clip right after trimming it no longer fails or sends a broken file: the upload waits for the save to finish, then sends the trimmed clip.",
  },
  {
    version: "0.1.155",
    date: "2026-12-02T11:12:20Z",
    notes: "When an upload fails, its notice has a button to try another host (like Litterbox when Catbox is down) and one to retry, so you don't have to open the clip again. A failed upload also no longer shows its error twice.",
  },
  {
    version: "0.1.154",
    date: "2026-12-02T10:50:51Z",
    notes: "The row of other clips under the editor is gone, leaving more room for the video. When a trim replaces the clip you're watching, it carries on from the same moment, still playing, without flashing or starting over.",
  },
  {
    version: "0.1.153",
    date: "2026-12-02T08:52:00Z",
    notes: "Folders that aren't games now sits right under Find the game in unsorted clips in Settings, since it only matters to the game finder.",
  },
  {
    version: "0.1.152",
    date: "2026-12-02T07:11:22Z",
    notes: "Leaving a clip while it saves and opening it again keeps the save's progress on the button, still counting smoothly up to 100%, instead of losing it.",
  },
  {
    version: "0.1.151",
    date: "2026-12-02T06:37:27Z",
    notes: "Settings has a coloured tile for each section, so they're quicker to tell apart. The More games list has a slim scrollbar again, showing when you point at the list. Code files ending in .ts are no longer mistaken for clips when Hindsight looks for clip folders on your drives.",
  },
  {
    version: "0.1.150",
    date: "2026-12-02T05:17:30Z",
    notes: "Hindsight opens with your clips already on the page instead of filling in, and thumbnails fade in once they've loaded. The More games list has no scrollbar: its edges fade where there's more to scroll. What's new is built into the app, so it shows straight away (even offline) and lists everything since the version you last saw. Settings: other recorders' folders are one list, each shown once, with a switch to show its clips and Move into Hindsight to move them in (Delete only for a folder with no clips left). Sharing picks a host from cards, with that host's setup in one place. Clips over 200 MB are compressed to fit Catbox instead of refused (you can turn it off). The accent colours no longer jump around when you pick one.",
  },
  {
    version: "0.1.149",
    date: "2026-12-01T18:17:24Z",
    notes: "Progress now counts up smoothly, one number at a time, instead of jumping: saving trims and edits, exporting, extracting, uploading, montage renders, Shrink, repair and heal, and downloads.",
  },
  {
    version: "0.1.148",
    date: "2026-12-01T18:09:26Z",
    notes: "Clip cards: the buttons you get when pointing at a clip are now a neat row of icons, with the name showing under the one you point at, so they no longer bunch up on small cards. More games: your recently clipped games come first, the game you're on is ticked, rows are tighter, and Enter picks the top search match.",
  },
  {
    version: "0.1.147",
    date: "2026-12-01T16:09:40Z",
    notes: "Studio's folded audio bar shows each track with a small live sound meter, and three one-time tips point out More tools (T), the audio tracks and holding the picture for 2x. Each tip shows once ever, and using the feature counts as seeing it.",
  },
  {
    version: "0.1.146",
    date: "2026-12-01T15:42:15Z",
    notes: "Upload errors are readable: when a host like Litterbox has trouble, Hindsight says so in a sentence (try again in a few minutes, or pick another host) instead of quoting its error page.",
  },
  {
    version: "0.1.145",
    date: "2026-12-01T10:20:53Z",
    notes: "The frame preview moves to the trim timeline: point anywhere on it to see that moment (to the tenth of a second with the split tool). The player's own seek slider is gone (fullscreen keeps one), and the backdrop behind its buttons is darker.",
  },
  {
    version: "0.1.144",
    date: "2026-12-01T10:08:31Z",
    notes: "The player's controls get a darker backdrop, so they stay easy to read over a bright, busy game HUD.",
  },
  {
    version: "0.1.143",
    date: "2026-12-01T09:58:21Z",
    notes: "The player gets a YouTube-style seek bar: it grows when you point at it and shows the frame and time under the mouse, with your trim, splits and cut parts along it. The timeline's playhead no longer hides under the trim handles. More tools shows its T shortcut.",
  },
  {
    version: "0.1.142",
    date: "2026-12-01T09:13:17Z",
    notes: "HEVC clips now play with their picture on PCs without Microsoft's HEVC Video Extensions: the sound starts right away with a Picture coming badge while Hindsight makes an H.264 preview copy on your graphics card, then the picture swaps in where you are. The newest clips get their copy ahead of time while the PC is idle. Trims, saves and exports still use the original.",
  },
  {
    version: "0.1.141",
    date: "2026-12-01T08:54:03Z",
    notes: "Studio gives the clip more room: play, skip, volume, time and speed now sit in the player itself (shown while paused, fading while playing), and the edit tools are one slim row of icons on the timeline's edge, with start, end and the trim's length on the right.",
  },
  {
    version: "0.1.140",
    date: "2026-12-01T08:47:13Z",
    notes: "Clips this PC can't show (HEVC without Microsoft's free HEVC Video Extensions) no longer play as a black box: Studio says why, links to the extensions, and offers Try again and Export H.264. With the Auto encoder, new clips record in H.264 until the player can show HEVC. Diagnostics show the real WebView2 version.",
  },
  {
    version: "0.1.139",
    date: "2026-12-01T05:57:56Z",
    notes: "Studio gives the clip more of the window: the sidebar shows icons only and the status bar tucks away while you edit, and the video fills all the free height (always in its own shape). Everything comes back on the other pages.",
  },
  {
    version: "0.1.138",
    date: "2026-12-01T05:35:52Z",
    notes: "Adds Test updates (Settings, Basics, Updates): get each new version first to try it before it goes to everyone. Leave it off unless you test Hindsight.",
  },
  {
    version: "0.1.137",
    date: "2026-12-01T05:29:29Z",
    notes: "Fixes Studio going quiet when you fold the audio tracks away: the microphone and other extra tracks now keep playing whether the tracks are open or folded.",
  },
  {
    version: "0.1.136",
    date: "2026-12-01T05:04:13Z",
    notes: "Studio keeps the audio tracks folded under the timeline: open them with the Audio tracks bar (Settings, Sound, can open them every time). Studio also gets a Focus view, the game picker is easier to search, and Montage can look for highlights in your clips with an AI that runs on your PC (beta).",
  },
  {
    version: "0.1.135",
    date: "2026-11-30T19:35:25Z",
    notes: "Optional local montage AI suggests transition and sound settings for review. Setup downloads a local model and runs it only when requested; recording stops its AI processes. The montage editor also adds manual beat alignment. Keep Whole now asks for confirmation. The Riot launcher is no longer detected as a game.\n\nThe AI is experimental and does not automatically identify kills. Suggested beats and edits need review.",
  },
  {
    version: "0.1.134",
    date: "2026-11-30T04:31:05Z",
    notes: "Fixes a startup crash introduced in 0.1.133. Resize handles have smoother rounded corners.",
  },
  {
    version: "0.1.133",
    date: "2026-11-30T03:49:18Z",
    notes: "Gallery and Folders switch with a gentler transition. Release notes load in the background and stay available as you move around the app.",
  },
  {
    version: "0.1.132",
    date: "2026-11-30T03:28:59Z",
    notes: "The installer and uninstaller now use the Hindsight logo, including the installer header.",
  },
  {
    version: "0.1.131",
    date: "2026-11-30T03:11:49Z",
    notes: "Improved diagnostics for navigation and unexpected shutdowns, with Windows crash and compatibility details when available. Removed the List view and clarified sharing options when Discord cannot preview a Catbox link.",
  },
  {
    version: "0.1.130",
    date: "2026-11-30T01:10:45Z",
    notes: "The recording area box (and the crop box in Studio) has easier handles: thick corner brackets, and you can grab any edge along its whole length. They stay inside the box so they are never cut off, the grid only shows while you drag, and the size sits at the bottom.",
  },
];
