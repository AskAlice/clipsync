<img src="assets/icon.svg" width="64" height="64" alt="">

# clipsync

Copy on your phone, paste on your computer, and the reverse. Login codes that arrive by SMS are
copied to your computers too. Everything is encrypted on your devices; Supabase only relays it.

Works on Android 10+, macOS 12+, Windows 10+ and Linux. There is no iPhone version yet.

## Install

Mac or Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/AskAlice/clipsync/main/setup.sh | bash
```

Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/AskAlice/clipsync/main/setup.ps1 | iex
```

This builds clipsync from source (installing Rust, and on Windows the Visual Studio C++ build tools, if missing) and
opens its menu. Run the same line again to update.

- **First computer:** choose "This is my first device". It creates a free Supabase project called `clipsync`: you log
  in, choose a region and confirm. This needs [Node.js](https://nodejs.org) once.
- **Other computers:** choose "Pair with a device I already set up" and paste the pairing string.
- **Android phone:** turn on USB debugging, connect it to a Mac or Linux computer, and choose "Install the app on a
  connected Android phone". This needs Android Studio and Java 17+. Then scan the QR code with the camera, copy the
  text, paste it into the app and follow the buttons.

After pairing, clipsync runs in the background, now and at every login. Type `clipsync` to open the menu again.
On Mac and Linux the source is kept in `~/.local/share/clipsync`.

<details><summary>Setting up Supabase by hand</summary>

Create a project, open its SQL editor and run
[`supabase/migrations/20261223000000_clipsync.sql`](supabase/migrations/20261223000000_clipsync.sql). In Realtime
settings, leave "Allow public access" on. Then run
`clipsync init https://YOUR-PROJECT.supabase.co YOUR-PUBLISHABLE-KEY` and choose "Start syncing" in the menu.

</details>

## Sending what you copy on the phone

Android only lets the current keyboard or the `shell` user read the clipboard in the background, so
pick one. Receiving clips and sending login codes work without either.

- **Shizuku or [Shizuku+](https://github.com/thejaustin/ShizukuPlus).** Keep your own keyboard. Shizuku must be
  running. Android shows "Shell pasted from your clipboard" when you copy; you can turn that off under
  Settings > Privacy > Show clipboard access.
- **Modified FUTO Keyboard.** No Shizuku needed. `futo/build.sh` builds it, and it installs next to the
  official one. It still has no internet permission: it passes copied text to clipsync, and only apps
  signed with your key can take part. Install clipsync first. Copies are
  only picked up while it is your active keyboard. FUTO's license allows modified copies for
  non-commercial use only.

## Good to know

- The pairing string is the key to your clipboard. It is stored in `~/.config/clipsync/pairing` in your
  home folder on every system, readable only by you. To replace it, delete that file, choose "This is my first device" again and re-pair every device.
- Supabase can see when you copy and roughly how much, but not the content. It keeps only the latest clip.
  Devices ignore anything older than 10 minutes, so their clocks need to be roughly right.
- Text only, up to 100 KB.
- Text that a password manager marks as private is not sent from Android, macOS or Windows. **Linux can't detect
  that yet, so passwords copied there are sent (encrypted) to your other devices.**
- On Linux, Wayland needs a compositor with the data-control protocol (KDE, Sway, Hyprland).
- Android 17 holds back SMS codes for three hours when they use the website autofill format
  (`@example.com #123456`). Ordinary codes arrive at once. Keep `targetSdk` at 36, or those are delayed too.

## Android signing key

Installing on a phone creates your own signing key: `android-signing.jks` and `android-signing.properties` in
`~/.config/clipsync`. Back up both: updates must be signed with the same key.

## Tests

`cd desktop && cargo test` and `cd android && ./gradlew test`. Each side also decrypts a message sealed by the
other, from `testdata/`.

## License

[MIT](LICENSE), except `futo/clipsync.patch` and the keyboard built from it: those are changes to FUTO Keyboard
and stay under FUTO's own license, which allows non-commercial use only.
