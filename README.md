<p align="center"><img src="docs/media/kazobi-promo-loop.webp" alt="Kazobi in action: changing scenes and playing sounds from a phone" width="100%"></p>

<h1 align="center">Kazobi</h1>
<p align="center"><b>Your OBS scenes show up on your phone by themselves.</b><br>Tap one to switch, or play a sound.<br>It works over your normal Wi-Fi, with no cable, hotspot or account.</p>
<p align="center"><a href="../../releases/latest"><b>Download for Windows</b></a> · <a href="#get-started">Get started</a> · <a href="#build-it-yourself">Build it yourself</a></p>

## Why this exists

Changing scenes in the middle of a game is annoying. You tab out, find OBS, click, and hope it was the right one. By the time you get to a sound effect, the joke is over. You can buy extra hardware for this, but you probably already have a phone next to your keyboard.

## What it does

Kazobi detects your OBS scenes automatically. It runs on your laptop, reads the scene list and puts a button for each one on your phone, so there's nothing to set up by hand.

| | |
|---|---|
| <img src="docs/media/phone.png" alt="Kazobi on a phone, with scenes above and sounds below" width="300"> | **Automatic scene detection**<br>Each one has a live preview. If you add, rename or delete a scene in OBS, the phone updates too. In testing, a tap reached OBS in about 43 ms (median).<br><br>**A soundboard**<br>Add MP3, WAV, OGG, FLAC or M4A files on the laptop, then play them from the phone. Give each one your own picture or pick one of the twelve pixel ones.<br><br>**A mic button**<br>One tap mutes you in OBS and Discord. |

### Sound settings

Every sound has its own volume, reverb, high pass and low pass. You can change them while it's playing. A limiter keeps loud moments from clipping.

<img src="docs/media/edit.png" alt="Sound editor with volume, reverb, high pass and low pass" width="560">

### Sounds in Discord

Choose your microphone (NVIDIA Broadcast works too) and Kazobi mixes your voice and your sounds into a single input. You'll need the free [VB-CABLE](https://vb-audio.com/Cable/) driver for this.

<img src="docs/media/microphone.png" alt="Microphone dialog that sends voice and sounds to Discord" width="420">

### Small

It's one 4 MB program written in Rust, with nothing to install. It used about 47 MB of memory in testing, and the page your phone loads is under 100 KB.

## Get started

1. You need OBS 28 or newer. Open **Tools > WebSocket Server Settings** and tick **Enable WebSocket server**. You only do this once.
2. Download `Kazobi-Windows.zip` from [Releases](../../releases/latest), unzip it, and open `Kazobi.exe`. Windows may show a warning because the app isn't code signed. Click **More info**, then **Run anyway**.
3. Connect your phone to the same Wi-Fi and scan the QR code.

It runs in the browser on Android and iPhone. Choose **Add to Home screen** if you want it to open like an app.

For your viewers to hear the sounds, set up one of these in OBS. Don't use both.

- **Settings > Audio > Desktop Audio = Default.** This is the easy way, but viewers hear everything your laptop plays.
- **Application Audio Capture**, set to `[Kazobi.exe]: Kazobi Sound`, added to each scene. This one only picks up Kazobi.

<details>
<summary><b>The phone can't open the page</b></summary>

- Use the same Wi-Fi on both devices, not mobile data.
- Don't use guest Wi-Fi. It usually stops devices from seeing each other.
- In Kazobi choose **Connection > Phone can't open the page? > Allow in firewall**.
</details>

<details>
<summary><b>My sounds don't come through on Discord</b></summary>

- In Discord open **Voice & Video** and set **Input Device** to **CABLE Output**.
- Set **Noise Suppression** to Standard or None. Krisp tends to remove sound effects.
- In OBS keep your real microphone. If you pick CABLE Output there, viewers hear every sound twice.
</details>

## Privacy

Nothing leaves your Wi-Fi. Kazobi reads the OBS password from your laptop's own settings and never sends it to the phone. Each phone gets its own key, and you can remove it whenever you like. The connection is plain HTTP, so only use it on a network you trust.

## Build it yourself

Install Rust from [rustup.rs](https://rustup.rs), then:

```sh
cargo build --release
cargo test
```

| File | What it does |
|---|---|
| `src/obs.rs` | Talks to OBS and reconnects by itself |
| `src/audio.rs` | Mixer, filters, reverb, limiter, microphone |
| `src/web.rs` | Serves the pages and decides who may do what |
| `src/app.rs` | Shared state, pairing, storage |
| `src/net.rs` | Finds the right Wi-Fi address |
| `src/win.rs` | Window, tray icon, firewall |
| `ui/` | Phone and laptop pages |

## Credits

Fonts: [Onest](https://fonts.google.com/specimen/Onest) and [Jersey 15](https://fonts.google.com/specimen/Jersey+15), SIL Open Font License. Pixel art is original. Kazobi is not affiliated with OBS Studio, Discord, NVIDIA or VB-Audio.
