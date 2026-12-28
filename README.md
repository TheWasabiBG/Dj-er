<img src="assets/icon.svg" alt="" width="96">

# Djer

Search, listen and download music and videos. Djer is free and open source, for Windows and for [umbrelOS](https://umbrel.com).

<img src="assets/welcome.jpg" alt="Djer's welcome: a record rises out of an orange folder between confetti" width="520">

## What it does

- Takes links to videos and whole playlists, or searches YouTube.
- Saves MP4, MP3, WAV or FLAC to the folder you choose.
- Plays a video's sound before you download it.
- Finds each song's tempo (BPM) and key, also as the Camelot code that DJs use.
- Downloads up to three at the same time, and remembers what you already have.
- Has no adverts and no account, and sends its makers nothing.

## Get it

### Windows 10 and 11

Take one file from [Releases](https://github.com/TheWasabiBG/Dj-er/releases/latest):

| File | For whom |
|---|---|
| `Djer.Setup.exe` | Most people. It installs Djer for you, without an administrator. |
| `Djer.Portable.zip` | A USB stick, or no installing. Unpack all of it, then open `Djer.exe`. |

Windows may say that it doesn't know the app, because it isn't signed. If you got it from this page, choose **More info**, then **Run anyway**.

### umbrelOS

1. Open the App Store on your Umbrel, choose ⋯, then **Community App Stores**.
2. Paste `https://github.com/TheWasabiBG/TheWasabiBG-Umbrel-Store` and choose **Add**.
3. Open that store and install Djer.

### Another server with Docker

```sh
docker run -d --name djer -p 127.0.0.1:8080:8080 -v djer-data:/data -v djer-songs:/downloads ghcr.io/thewasabibg/djer:1.1.0
```

Then open `http://localhost:8080` on that computer.

> [!WARNING]
> Djer has no login of its own. umbrelOS puts its own in front of it. Anywhere else, don't open it to the internet: anyone who reaches it can use it.

## How to use it

1. **Choose a folder** on the left. That is where the next downloads go. On Windows, add any folder you like, and right-click one to edit it. On umbrelOS, **New folder** makes one in Files, Downloads, Djer, and a right click or the dots rename or delete it. Only an empty folder can be deleted.
2. **Paste a link** in the box at the top, or type a song. Then choose **Add** or **Search**. You can also drop a link on the window to put it in the box. Several links at once work too.
3. **Listen** with the play button on a picture. The player opens, where you can pause, skip 10 seconds back or forward, or go anywhere on the timeline. Closing it stops the sound.
4. **Tick what you want.** A playlist arrives ticked, search results don't. The box beside the title ticks all of them.
5. **Choose the format** beside the box at the top.
6. **Choose Download.** You can add more while it works.

| Format | Good for |
|---|---|
| MP4 | Video |
| MP3 | Music that plays everywhere, in small files |
| WAV | DJ programs and players that want it. Very large files. |
| FLAC | Like WAV, but smaller |

YouTube's sound is already compressed. WAV and FLAC keep what is there, but can't make it better than the original.

The clock opens the **history**, with the tempo and key of each song. On umbrelOS you can also save a song from there to the device in your hand. The **settings** beside it change the look, the highest MP4 quality, cover pictures, the BPM and key finder, and how many downloads run at the same time.

## When something doesn't work

| What you see | What to do |
|---|---|
| "YouTube has paused downloads from your connection" | YouTube thinks you are a robot. Wait an hour, then try again. Fewer downloads at the same time help. |
| Downloads suddenly fail | YouTube changed something. Djer looks for a newer yt-dlp every week, when it starts. |
| A video is private, age-restricted or not available | Djer can't download it. |
| A tempo is half or double what you hear | It is an estimate. Fast songs can show half. |

Still stuck? [Open an issue](https://github.com/TheWasabiBG/Dj-er/issues) with the link you used and the words you saw.

## Disclaimers

- **Only download what you may.** That means your own videos, videos in the public domain or under a free licence, and whatever the owner or your country's law lets you copy. You are responsible for what you download and what you do with it, such as playing it in public.
- **YouTube's terms** don't allow downloading, except where YouTube itself offers it or the owner and YouTube agree. Using Djer can break them, and YouTube can limit your connection or account.
- **Not connected to anyone.** Djer isn't made, supported or approved by YouTube, Google or Umbrel. Their names belong to them.
- **It opens no locks.** Djer doesn't get around paid access, private videos or copy protection (DRM). Please don't ask for that.
- **Tempo and key are estimates.** Check them by ear before you mix.
- **No guarantee.** Djer comes as it is, without any warranty, and may stop working whenever a website changes. The [licence](LICENSE) has the exact words.
- This is not legal advice.

## Your privacy

Djer talks to the website you download from, to YouTube when you search, and to GitHub for its tools and their updates. Settings and history stay on your computer or your Umbrel.

## Build it yourself

- Windows app: `cargo build --release`, then use `target\release\Djer.exe`.
- Server: `docker build -t djer .`
- Tests: `cargo test`, and the same in `server` on Linux. Add `-- --include-ignored` to also run the real downloads.
- A new version: change it in both `Cargo.toml` files and in `installer.iss`, then push a tag such as `v1.0.1`. GitHub then builds the setup file, the portable zip and the server's image.

| Where | What |
|---|---|
| `src` | The Windows app. The server uses its `download.rs`, `saved.rs` and `analyse.rs` too. |
| `server` | The server and its web page |
| `installer.iss` | The setup file, made with Inno Setup. It packs the tools in `bin`. |

The Windows app keeps its settings, history and tools in `%LOCALAPPDATA%\Djer`, or in a folder named `Djer Data` beside `Djer.exe` if there is one. It downloads missing tools itself.

## Licence

Djer is [MIT](LICENSE). It works with [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org) and [Deno](https://deno.com), which have [their own licences](assets/About%20these%20tools.txt). The fonts are Geist and Geist Mono ([OFL](assets/fonts/OFL.txt)).
