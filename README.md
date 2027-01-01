<p align="center">
  <img src="src-tauri/icons/icon.png" alt="FogChamp logo" width="112" />
</p>

<h1 align="center">FogChamp</h1>

<p align="center">
  A League of Legends companion for Windows and macOS.<br/>
  It sets up your build, records your game, and shows you what to work on next.
</p>

<p align="center">
  <a href="#download--install">Download</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#what-is-different-from-querylol">Changes from the original</a> ·
  <a href="#privacy">Privacy</a> ·
  <a href="#build-it-yourself">Build it yourself</a>
</p>

![Home: today's games, the goal for the next game, the LP graph, a recurring mistake and recent games](screenshots/home.png)

## The idea

Most companion apps help you until the game starts. FogChamp is built around what happens between your games:

1. **Prepare.** Runes, spells and items are in the client when you lock in, adjusted to your lane opponent.
2. **Play.** The app keeps quiet. Hold TAB for your build, your goal and the objective timers.
3. **Review.** The game is recorded, and every kill, death and mistake is one click away in the video.
4. **Improve.** One goal for the next game, and a reminder of the mistake you keep making.

It is built with Tauri (Rust) and React: a small app, with no Overwolf, no Electron, no ads and no account.

FogChamp is a fork of [QueryLoL](https://github.com/ishtartec/query-lol-desktop) by ishtartec, which laid the foundation. See [what is different](#what-is-different-from-querylol).

## What it does

### Champion select

![Champion select: build options with win rates, the lane plan and both teams](screenshots/champ-select.png)

- **Your build, applied for you.** Runes, summoner spells, skill order and an item set from OP.GG. Up to three options for each part, with win rate, games and pick rate; click one to use it instead.
- **Adjusted to your opponent.** In top, jungle and mid, the build changes where players clearly build differently in that matchup.
- **Lane plan.** What to do at each level, tips about range and cooldowns, your own record in the matchup, and a note you can write for next time.
- **Draft help.** Pick and ban suggestions, strengths and gaps in both teams, and items against the enemy team. In ARAM, the bench sorted by win rate.

The app never picks, bans or accepts a game by itself.

### In game

![The TAB overlay during a game: kills, gold in items, build, skill order, goal and the next objective](screenshots/overlay.jpg)

- **TAB overlay.** Gold in items per lane, your build and skill order, your matchup note, your goal and the next objectives.
- **Small stats box.** Your own numbers on screen all the time, if you want it. You choose which ones, where and how big.
- **Voice cues.** Optional: a voice says when an objective is about to spawn.

### After the game

![Post-game: score, placement, recording, best plays, comparison with the lane opponent, scoreboard and mistakes](screenshots/post-game.jpg)

- **Score and placement.** Every player is measured against what is normal for the role and placed 1st to 10th. All of it comes from [one model](src/postgameScore.ts) that you can read.
- **You against your lane opponent** in combat, farming, vision and survival, plus numbers by game phase, damage dealt and taken, and the gold lead.
- **Mistakes to review.** Only things that can be checked, such as dying with over 1,300 gold unspent or dying again right after respawning.
- **Copy for Claude.** Copies the game as text with a question, to paste into an AI of your choice. Other players appear by champion only.

### Recordings

![The recording player: video, gold lead with markers, key moments and clip export](screenshots/recording.jpg)

- **Automatic.** Turn on *Record games* and every game is recorded on the graphics card, with the game's sound.
- **Jump to what matters.** Kills, deaths, objectives and mistakes are marked on the gold lead. Or press *Review* to see only the good plays and the mistakes.
- **Clips.** Mark a start and an end and save an MP4 to Downloads, at once and in full quality.
- **Under control.** The last 10 games are kept, within a size you choose (15 GB to begin with). Games you mark with *Keep* are never deleted.

In fullscreen the controls fade while you watch:

![The recording player in fullscreen, with the gold lead and markers below the video](screenshots/recording-full.jpg)

### Between games

![Match history: recordings on top, then games with opponent, items, placement and LP](screenshots/match-history.jpg)

- **One goal at a time**, such as five deaths or fewer, checked after each ranked or normal game.
- **Your recurring mistake**, with a button that plays it from your recordings.
- **Your LP, champions and rank average.** An LP graph, which champions to play, practise or drop, and your numbers against the measured average of your rank.
- **Match history** with lane opponent, items, placement, LP won or lost, and the recording.

Home works without the client running too, with a button that starts League.

<sub>The player and the games in these pictures are made up. The pictures of the game itself are from real recordings.</sub>

## What is different from QueryLoL

FogChamp started from QueryLoL 0.28.0. The automatic builds, drafting tools, TAB overlay, post-game screen and recording were there already. This is what has changed.

### New

| | |
|---|---|
| **Home** | New first page: goal, recurring mistake, LP graph, champion pool and comparison with your rank |
| **Post-game** | New summary with scores, placement among all ten, comparison with the lane opponent, best plays and LP won or lost |
| **Recording player** | Short review of good plays and mistakes, fullscreen, post-game screen below the video, size limit, smaller files on Apple silicon |
| **Champion select** | Several build options per part, matchup tips, a pick advisor, and one tidy item set per champion |
| **Overlay** | Adjustable size and background, skill order, note and goal, and the small stats box |
| **Averages** | Measured per rank and role, instead of estimates |
| **Settings** | A window of its own; on a Mac it lists what macOS allows the app |
| **ARAM: Mayhem and other modes** | Right names, ARAM builds, and no lanes where there are none |

### Fixed

- Your own item sets and rune pages are kept. Applying a build used to delete all your item sets and your first rune page.
- Recordings open at once, keep their game information, and no longer stop when the encoder skips frames. On Windows, recording goes over to the processor if the graphics card's encoder fails.
- Gold counts the full price of items, and recordings show the real gold lead.
- You and your team are found reliably, and past games show each role once per team.
- The overlay shows over fullscreen League on a Mac, and is no longer cut off.
- Settings are saved safely with a backup, the app recovers from errors, and only one copy runs at a time on Windows.

### Removed

- **In-game features that could break Riot's rules**: enemy spell and buff timers, enemy item alerts, recall, wave and ward advice, live item advice, and labels on other players.
- **Accepting games and locking in champions** automatically.
- **The in-app updater**, because it would have installed the original.

<details>
<summary><b>Version history</b></summary>
<br/>

| Version | Changes |
|---|---|
| **0.29.29** | The pictures of your recordings no longer load again each time you open Match history |
| **0.29.28** | Recordings in fullscreen: the markers stand above and below the gold lead, so its line no longer runs through them |
| **0.29.27** | Recordings in fullscreen: the strip below the video also shows kills, deaths, objectives and mistakes. The gold lead is blue when your team is ahead and red when it is behind, and uses the whole height |
| **0.29.26** | Settings, notes and LP history survive a crash or a full disk while they are saved, and a damaged file is replaced from a backup. The app starts again by itself after an error, and writes it to the log. A reconnect during a game no longer loses what was followed before it. Recordings can be held to a size (15 GB to begin with). Mac: the overlay should no longer jump when a fullscreen game starts |
| **0.29.25** | A game keeps its summary, goal and recording also when the client never gives its stats: they are then read from match history. A recording is always closed after the game, also when League is closed first |
| **0.29.24** | Mac: FogChamp stays a normal app with its window and Dock icon during a game |
| **0.29.23** | The summary opens on the client's honor screen already, so a game you leave from there keeps its summary and its recording. Recordings saved without their game are linked to it afterwards |
| **0.29.22** | Mac: first attempt at keeping the window when a game starts; a closed window comes back with a click on the Dock icon |
| **0.29.21** | ARAM: Mayhem is treated as ARAM: its own name, ARAM builds in champion select, and no lanes, lane opponents or dragon timers in any ARAM game. Swiftplay, Arena and other modes have their names too |
| **0.29.20** | The small stats box stays whole and in its place: it is checked against the screen four times a second, also when the game changes the resolution, and is never wider than the screen |
| **0.29.19** | Lighter in the background and at the start: League is also found through Riot's list of installed games, TAB is only watched during a game, item texts are saved for a day, and the font is part of the app |
| **0.29.18** | Item tooltips say how much: damage, healing, cooldowns and durations of passives and actives, from the game's own files |
| **0.29.17** | Updated libraries, with every known security hole in them closed. Nothing looks or works differently |
| **0.29.16** | Settings in a window of their own, in sections: General, Overlay, Recording and, on a Mac, macOS access |
| **0.29.15** | New LP graph: one clean line in the colour of your rank, with a line for your next promotion; point at it to see each game, or show the last 24 hours, week or month. Item tooltips show the price, one stat per line with the game's icon, and each passive or active under its name. Today's games are now on Home, and the comparison with your rank shows every number, one role at a time. The Games page is called Match history, and its opponents, items and places load much faster |
| **0.29.14** | The Progress page is gone: all your champions and the comparison with your rank's average are on Home. Recent games show who you played against (the enemy jungler when you jungle). Removed the respawn countdown on the TAB overlay and the ward tips in champion select |
| **0.29.13** | Champion select leaves out build options with fewer than 100 games, unless everybody picks them. Recordings on Macs with Apple silicon are about a third smaller (HEVC; H.264 can be chosen in Settings). The small stats box no longer slides off the right edge or shows a line below it. The mouse pointer hides with the controls in a fullscreen recording |
| **0.29.12** | Champion select lists the options for runes, core items, spells, start items, boots and skill order, with win rate, games and pick rate. A click puts one in the client, and it stays chosen when the build is adjusted to your lane opponent |
| **0.29.11** | New version of the logo: the mid lane is a rising graph, your base a record button. The recording review also shows your good plays, with a switch between all, good plays and mistakes. Teasers of your really good plays after a game. The player list shows the rank everyone had when the game started |
| **0.29.10** | The games in the match history show your lane opponent, items, place among the ten players and LP won or lost |
| **0.29.9** | Recordings: volume and mute (`M`), kept for next time. In fullscreen the gold lead stays below the video, small, while everything else fades. The small stats box can stand anywhere: drag it on a picture from your own recording (gear → *Place it on a picture of your game*) |
| **0.29.8** | The TAB overlay can be made up to 200%, and stands in two columns when one would be taller than the screen. On a Mac it is 150% unless you pick another size |
| **0.29.7** | The small stats box and the TAB overlay are no longer cut off when enlarged. macOS: the overlay is over fullscreen League from the start, without the thin frame around it |
| **0.29.6** | macOS: the settings show every access the app needs from macOS, with a button for each; versions built with `scripts/build-mac.sh` keep the permissions you gave the one before. The small stats box has its own size, larger on a Mac |
| **0.29.5** | The game's post-game screen is under the recording: scroll down while you watch. A click on a mistake or death there jumps to it in the video |
| **0.29.4** | The recording player is back to its earlier layout. Filling the screen with the video, with controls over it that fade, is now only in fullscreen (`F`, double-click or the button) |
| **0.29.3** | The recording player fills the window and has fullscreen (`F` or double-click); the controls lie over the picture and fade while you watch (`H` hides them at once). macOS: if fullscreen League still covers the TAB overlay, the app tries two more ways to get in front, and logs which one works |
| **0.29.2** | macOS: the TAB overlay should also show over fullscreen League, and Home says when the permission for it is missing, with a button to fix it. Kills and deaths grouped under the gold chart, one entry per death under mistakes, best stretch and deaths per 10 minutes in Copy for Claude |
| **0.29.1** | LP graph on the home screen, with a band for each division |
| **0.29.0** | New name and logo: FogChamp. Settings, notes and recordings are moved over at the first start; item sets are named `Ahri (FogChamp) · …`, rune pages `Fog: Ahri` |
| **0.28.27** | LP won or lost at the top of the post-game screen; match history and LP are updated after pressing Back early |
| **0.28.26** | Copy for Claude: marks deaths in the last 30 seconds, and points out more cases where gold and CS do not match |
| **0.28.25** | Past matches: each role once per team, where the client could list two tops and no bot; old placements are worked out again |
| **0.28.24** | Post-game header shows kills and objectives of both teams instead of spells and items, and a clearer score; tooltips for Copy for Claude and matchup tips; objectives in the Claude text |
| **0.28.23** | Dying again soon after respawning no longer claims where it happened; Copy for Claude says "enemy jungler" and points out when gold and CS do not match |
| **0.28.22** | "Copy for Claude" on the post-game summary: the game as text with a question for an AI |
| **0.28.21** | Less work during a game: only the live numbers are sent each second, and not to a minimised main window. GitHub builds reuse compiled libraries |
| **0.28.20** | New home screen that also works without the client, short review of deaths and mistakes, recurring mistakes, adjustable stats box, Start League button, measured averages per rank and role, fairer post-game ranking, unused code removed |
| **0.28.19** | Enemy lane estimate from 0.28.18 removed; GitHub builds the Windows version only |
| **0.28.18** | Pick advisor, likely enemy lanes, CS and gold per minute always on screen, build found when opened mid-game, waits for the login |
| **0.28.17** | Tray icon on Windows: closing the window keeps the app running, or quits it (setting) |
| **0.28.16** | Removed in-game features that could break Riot's rules |
| **0.28.15** | Gold lead: full item prices in live games, real gold in recordings |
| **0.28.14** | Picture and sound in step in converted recordings; those converted by 0.28.13 are repaired at the next start |
| **0.28.13** | Long recordings play in the app: rewritten as plain MP4 after the game, existing ones at the next start |
| **0.28.12** | Live game screen scrolls, build panel follows your own items, failed build fetches are retried, right team on objectives |
| **0.28.11** | Recording on the processor with automatic switch, one copy at a time, voice cue settings, damage taken and wards on the scoreboard, GitHub Actions on Node 24 |
| **0.28.10** | Phases and gold from the match's own timeline, also for past games; ranking adjusted; more highlights |
| **0.28.9** | Ward cue only with a Control Ward in your inventory |
| **0.28.8** | Voice cues reset between games; time limits, no blocking requests, OP.GG cache |
| **0.28.7** | Finds you and your team reliably; tips only for your own lane |
| **0.28.6** | "Applied to client" is a reapply button |
| **0.28.5** | New role-adjusted ranking; 1st place is the MVP; objective damage and ally healing count |
| **0.28.4** | One voice cue at a time |
| **0.28.3** | New post-game summary |
| **0.28.2** | Version and build number in Settings |
| **0.28.1** | First fork version: item sets, rune pages, overlay additions, matchup tips, badges, ranking, recording fixes, log file |
| 0.28.0 | The original this fork is based on |

</details>

## Download & install

**Coming from QueryLoL?** Quit it and start FogChamp. Your settings, notes, LP history and recordings are moved over the first time. Then you can uninstall QueryLoL.

### Windows

1. Open the newest green run under [Actions](../../actions/workflows/build.yml) and download `FogChamp-windows`. You need to be signed in to GitHub.
2. Unzip it and run the installer. The app is not code-signed, so SmartScreen warns you: choose **More info**, then **Run anyway**.
3. Set League to **Borderless** under Settings → Video. The overlay needs it, and recording may not work in exclusive Fullscreen.

Recording on Windows is in beta. The log is in `%APPDATA%\app.fogchamp.desktop\logs\fogchamp.log`.

### macOS (Apple silicon)

1. Download [`scripts/build-mac.sh`](scripts/build-mac.sh) and run it in Terminal. It builds the newest version; everything it needs stays in `~/FogChamp-build`.

   ```bash
   bash ~/Downloads/build-mac.sh
   ```

2. Drag FogChamp from the window that opens into Applications.
3. Allow **Accessibility** for the TAB overlay, and **Screen Recording** if you want to record. The gear → *macOS access* shows what is missing and opens the right page. Restart the app afterwards.

Recording needs macOS 13 or later. To update, run the script again.

## Privacy

Settings, notes, match data and recordings stay on your computer. There is no account and no tracking, and FogChamp has no server.

The app reads your game from the League client on your own computer, and fetches the rest:

| Source | Used for |
|---|---|
| League client and Live Client Data (local) | Game state, match history, ranks, live numbers, applying builds |
| [OP.GG](https://op.gg) | Builds, counters and win rates, by champion, role and region |
| Data Dragon, CommunityDragon and Riot's video server | Icons, item texts and ability clips |

Averages per rank come with the app and are from [Fogbreak](https://fogbreak.eu/numbers-by-rank/) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), [Facecheck.gg](https://facecheck.gg) and [METAsrc](https://www.metasrc.com).

## Build it yourself

You need [Node.js 22](https://nodejs.org/), [Rust](https://www.rust-lang.org/tools/install) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```bash
corepack enable
pnpm install
pnpm tauri dev
```

| Command | What it does |
|---|---|
| `pnpm tauri build` | Builds the installer |
| `pnpm test` | Frontend tests |
| `cd src-tauri && cargo test` | Backend tests |

The Rust side talks to the League client, records and fetches data; the React side only draws what it is sent. [CLAUDE.md](CLAUDE.md) describes the parts in detail.

| Part | Built with |
|---|---|
| App | [Tauri 2](https://tauri.app/), Rust, React 19, TypeScript, Vite |
| Recording on macOS | ScreenCaptureKit, AVAssetWriter |
| Recording on Windows | Windows Graphics Capture, Media Foundation, WASAPI |

## Credits

- [QueryLoL](https://github.com/ishtartec/query-lol-desktop) by ishtartec, the app this is a fork of
- The pick advisor is adapted from [victorcarmo2003's fork](https://github.com/victorcarmo2003/query-lol-desktop), and live game fixes from [3lljay's fork](https://github.com/elljay619/3lljay-querylol)

## Disclaimer

FogChamp is not endorsed by Riot Games and does not reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

## License

[MIT](LICENSE)
