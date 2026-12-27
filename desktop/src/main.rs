mod clip;
mod net;
mod setup;
mod tui;
mod wire;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::{fs, io::{IsTerminal, Write}, path::PathBuf, process::{Command, Stdio}};
use std::{sync::mpsc, thread, time::Duration};
use wire::{Crypto, Inbox, MAX_TEXT, Msg, Pairing, Result, now_ms};

const HELP: &str = "clipsync: end-to-end encrypted clipboard sync

  clipsync                                  open the menu: pair, start syncing, add devices
  clipsync init <supabase-url> <anon-key>   create a new pairing on the first computer
  clipsync join                             paste a pairing string from another device
  clipsync show                             show the pairing QR code and string again
  clipsync run                              sync until stopped";

fn config_path() -> Result<PathBuf> {
    Ok(match std::env::var_os("XDG_CONFIG_HOME") {
        Some(d) => PathBuf::from(d),
        None => std::env::home_dir().ok_or("no home folder")?.join(".config"),
    }.join("clipsync/pairing"))
}

fn load() -> Result<Pairing> {
    let s = fs::read_to_string(config_path()?).map_err(|_| "not paired yet; run `clipsync init` or `clipsync join`")?;
    Pairing::decode(&s)
}

fn save(p: &Pairing) -> Result<()> {
    Crypto::new(p)?;
    let path = config_path()?;
    fs::create_dir_all(path.parent().unwrap())?;
    // create_new: replacing a pairing silently would cut off every other device.
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    // On Windows the user's profile folder is already closed to other users.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&path)
        .map_err(|e| format!("{}: {e} (delete it first to pair again)", path.display()))?;
    writeln!(f, "{}", p.encode())?;
    Ok(())
}

/// `invert` suits printing on a dark terminal; the TUI sets its own colors instead.
fn qr(s: &str, invert: bool) -> Result<String> {
    use qrcode::render::unicode::Dense1x2::{Dark, Light};
    let (dark, light) = if invert { (Light, Dark) } else { (Dark, Light) };
    Ok(qrcode::QrCode::new(s)?.render().dark_color(dark).light_color(light).build())
}

fn show(p: &Pairing) -> Result<()> {
    let s = p.encode();
    println!("{}\n\n{s}\n\nThis string is the key to your clipboard. Only give it to your own devices.", qr(&s, true)?);
    Ok(())
}

fn new_pairing(url: &str, key: &str) -> Result<Pairing> {
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret)?;
    let p = Pairing { url: url.trim_end_matches('/').into(), key: key.into(), secret: URL_SAFE_NO_PAD.encode(secret) };
    Pairing::decode(&p.encode())
}

fn notify(text: &str) {
    let r = if cfg!(target_os = "macos") {
        Command::new("osascript").args(["-e", "on run a", "-e",
            "display notification (item 1 of a) with title \"clipsync\"", "-e", "end run", text])
            .stdout(Stdio::null()).stderr(Stdio::null()).status()
    } else if cfg!(windows) {
        // The text goes in a variable, never into the script, so it can't run as code.
        Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command",
            "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
             $n = New-Object System.Windows.Forms.NotifyIcon; \
             $n.Icon = [System.Drawing.SystemIcons]::Information; $n.Visible = $true; \
             $n.ShowBalloonTip(5000, 'clipsync', $env:CLIPSYNC_TEXT, 'Info'); \
             Start-Sleep 6; $n.Dispose()"])
            .env("CLIPSYNC_TEXT", text)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()
    } else {
        Command::new("notify-send").args(["clipsync", text]).stdout(Stdio::null()).stderr(Stdio::null()).status()
    };
    if r.is_err() { eprintln!("(no desktop notifications available)") }
}

fn run() -> Result<()> {
    let p = load()?;
    let crypto = Crypto::new(&p)?;
    let mut id = [0u8; 8];
    getrandom::fill(&mut id)?;
    let mut inbox = Inbox::new(URL_SAFE_NO_PAD.encode(id));
    let mut clip = clip::Clip::new()?;
    let net = net::Net { p, channel: crypto.channel.clone() };

    let (in_tx, in_rx) = mpsc::channel();
    let (out_tx, out_rx) = mpsc::channel::<String>();
    let listener = net.clone();
    thread::spawn(move || listener.listen(in_tx));
    // Sending has its own thread so a slow network never delays the clipboard.
    thread::spawn(move || {
        while let Ok(mut payload) = out_rx.recv() {
            let mut tries = 0;
            loop {
                while let Ok(newer) = out_rx.try_recv() { payload = newer; tries = 0 }
                match net.push(&payload) {
                    Ok(()) => break,
                    Err(e) => {
                        tries += 1;
                        eprintln!("send failed ({tries}/5): {e}");
                        if tries == 5 { break }
                        thread::sleep(Duration::from_secs(1 << tries));
                    }
                }
            }
        }
    });

    println!("syncing; Ctrl-C to stop");
    loop {
        // Never log clipboard text.
        match in_rx.recv_timeout(Duration::from_millis(400)) {
            Ok(payload) => match crypto.open(&payload) {
                Ok(m) if inbox.accept(&m, now_ms()) => {
                    let otp = m.kind == "otp";
                    match clip.set(&m.text, otp) {
                        Ok(()) => println!("received {} ({} bytes)", m.kind, m.text.len()),
                        Err(e) => eprintln!("could not set clipboard: {e}"),
                    }
                    if otp { thread::spawn(move || notify(&format!("Code {} copied", m.text))); }
                }
                Ok(_) => {}
                Err(e) => eprintln!("ignored a message: {e}"),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(e) => return Err(e.into()),
        }
        if let Some(text) = clip.poll() {
            if text.is_empty() { continue }
            if text.len() > MAX_TEXT { eprintln!("skipped: over {MAX_TEXT} bytes"); continue }
            println!("sending clip ({} bytes)", text.len());
            out_tx.send(crypto.seal(&Msg { from: inbox.me.clone(), ts: now_ms(), kind: "clip".into(), text }))?;
        }
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["init", url, key] => {
            let p = new_pairing(url, key)?;
            save(&p)?;
            show(&p)
        }
        ["join"] => {
            // Read from stdin so the secret doesn't land in shell history.
            println!("Paste the pairing string, then press Enter:");
            let mut s = String::new();
            std::io::stdin().read_line(&mut s)?;
            save(&Pairing::decode(&s)?)?;
            println!("Paired. Start it with: clipsync run");
            Ok(())
        }
        ["show"] => show(&load()?),
        ["run"] => run(),
        [] if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() => tui::run(),
        _ => { println!("{HELP}"); Ok(()) }
    }
}
