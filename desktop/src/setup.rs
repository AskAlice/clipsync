//! What the TUI drives: creating the Supabase project, and syncing in the background at every login.
use crate::{config_path, net::Net, new_pairing, wire::{Crypto, Pairing, Result}};
use serde_json::Value;
use std::{fs, io::{ErrorKind, Write}, path::PathBuf, process::{Command, Stdio}, thread::sleep, time::Duration};

const CONFIG: &str = include_str!("../../supabase/config.jsonc");
const MIGRATION: &str = "20261223000000_clipsync.sql";
const SQL: &str = include_str!("../../supabase/migrations/20261223000000_clipsync.sql");

/// Runs the Supabase CLI in `dir`. Pinned: its output format differs between versions.
fn supabase(dir: &PathBuf, args: &[&str]) -> Command {
    let mut c = Command::new(if cfg!(windows) { "npx.cmd" } else { "npx" });
    c.args(["-y", "supabase@3.8.0"]).args(args).current_dir(dir);
    c
}

fn step(mut c: Command, what: &str) -> Result<()> {
    if c.status()?.success() { Ok(()) } else { Err(format!("{what} failed").into()) }
}

fn json(mut c: Command, what: &str) -> Result<Value> {
    let o = c.args(["-o", "json"]).stdin(Stdio::null()).stderr(Stdio::inherit()).output()?;
    if !o.status.success() { return Err(format!("{what} failed").into()) }
    Ok(serde_json::from_slice(&o.stdout)?)
}

/// (ref, status) of the project called clipsync.
fn project(list: &Value) -> Option<(String, String)> {
    let p = list.as_array()?.iter().find(|p| p["name"] == "clipsync")?;
    Some((p["id"].as_str()?.into(), p["status"].as_str()?.into()))
}

fn publishable_key(keys: &Value) -> Option<String> {
    let keys = keys.as_array()?;
    let k = keys.iter().find(|k| k["type"] == "publishable").or_else(|| keys.iter().find(|k| k["name"] == "anon"))?;
    Some(k["api_key"].as_str()?.into())
}

/// Creates or reuses the Supabase project. Talks to the user on the plain terminal, not in the TUI,
/// because the Supabase CLI asks its own questions.
pub fn first_device() -> Result<Pairing> {
    println!("Setting up Supabase, which relays your encrypted clips (free account: https://supabase.com)\n");
    let dir = config_path()?.with_file_name("supabase-setup");
    fs::create_dir_all(dir.join("supabase/migrations"))?;
    fs::write(dir.join("supabase/config.jsonc"), CONFIG)?;
    fs::write(dir.join("supabase/migrations").join(MIGRATION), SQL)?;

    let list = || json(supabase(&dir, &["projects", "list"]), "Listing your Supabase projects");
    let signed_in = supabase(&dir, &["projects", "list"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()
        .map_err(|e| if e.kind() == ErrorKind::NotFound {
            "Node.js is needed once, to set up Supabase. Install it from https://nodejs.org, then try again".into()
        } else { e.to_string() })?;
    if !signed_in.success() { step(supabase(&dir, &["login"]), "Logging in to Supabase")? }

    let mut found = project(&list()?);
    if found.is_some() {
        print!("Use your existing Supabase project 'clipsync'? [y/N] ");
        std::io::stdout().flush()?;
        let mut a = String::new();
        std::io::stdin().read_line(&mut a)?;
        if !a.trim_start().starts_with(['y', 'Y']) {
            return Err("rename that project in the Supabase dashboard, then try again".into());
        }
    } else {
        step(supabase(&dir, &["projects", "create", "clipsync"]), "Creating the project")?;
        found = project(&list()?);
    }
    let mut tries = 0;
    let id = loop {
        let (id, status) = found.ok_or("the new project isn't in your list yet; try again")?;
        match status.as_str() {
            "ACTIVE_HEALTHY" => break id,
            "INACTIVE" => return Err("the Supabase project is paused; resume it in the dashboard, then try again".into()),
            _ if tries == 60 => return Err("the Supabase project is still starting; try again in a few minutes".into()),
            _ => println!("waiting for the project to start ({status})"),
        }
        tries += 1;
        sleep(Duration::from_secs(5));
        found = project(&list()?);
    };
    let remote = format!("--remote={id}");
    step(supabase(&dir, &["db", "push", &remote]), "Setting up the database")?;
    let key = publishable_key(&json(supabase(&dir, &["projects", "api-keys", &remote]), "Reading the project's key")?)
        .ok_or("the project has no publishable key; create one under Project Settings > API Keys, then try again")?;

    let p = new_pairing(&format!("https://{id}.supabase.co"), &key)?;
    let net = Net { channel: Crypto::new(&p)?.channel, p };
    println!("checking that Supabase answers (up to a minute)");
    // The API can take a moment to notice the new functions.
    let mut tries = 0;
    while let Err(e) = net.pull() {
        if tries == 12 { return Err(format!("Supabase isn't answering as expected: {e}").into()) }
        tries += 1;
        sleep(Duration::from_secs(5));
    }
    Ok(net.p)
}

fn quiet(cmd: &str, args: &[&str]) -> Result<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{cmd}: {e}"))?;
    if !o.status.success() { return Err(format!("{cmd}: {}", String::from_utf8_lossy(&o.stderr).trim()).into()) }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn launchd_domain() -> Result<String> { Ok(format!("gui/{}", quiet("id", &["-u"])?.trim())) }

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// Other clipsync processes: this one is the TUI.
fn not_me() -> String { format!("PID ne {}", std::process::id()) }

/// Is clipsync running in the background?
pub fn syncing() -> bool {
    if cfg!(target_os = "macos") {
        launchd_domain().and_then(|d| quiet("launchctl", &["print", &format!("{d}/dev.clipsync")]))
            .is_ok_and(|s| s.contains("state = running"))
    } else if cfg!(windows) {
        quiet("tasklist", &["/NH", "/FI", "IMAGENAME eq clipsync.exe", "/FI", &not_me()])
            .is_ok_and(|s| s.contains("clipsync.exe"))
    } else {
        quiet("systemctl", &["--user", "is-active", "clipsync"]).is_ok()
    }
}

/// Starts clipsync now and at every login, or stops both.
pub fn set_syncing(on: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().ok_or("clipsync is in a folder with an unusual name")?;
    if cfg!(target_os = "macos") {
        let plist = std::env::home_dir().ok_or("no home folder")?.join("Library/LaunchAgents/dev.clipsync.plist");
        if !plist.exists() { return Err("install clipsync with setup.sh first".into()) }
        let domain = launchd_domain()?;
        let service = format!("{domain}/dev.clipsync");
        quiet("launchctl", &[if on { "enable" } else { "disable" }, &service])?;
        let loaded = quiet("launchctl", &["print", &service]).is_ok();
        if on && !loaded { quiet("launchctl", &["bootstrap", &domain, &plist.to_string_lossy()])?; }
        else if on { quiet("launchctl", &["kickstart", &service])?; }
        else if loaded { quiet("launchctl", &["bootout", &service])?; }
    } else if cfg!(windows) {
        if on {
            let run = format!("conhost.exe --headless \"{exe}\" run");
            quiet("reg", &["add", RUN_KEY, "/v", "clipsync", "/d", &run, "/f"])?;
            if !syncing() { Command::new("conhost.exe").args(["--headless", exe, "run"]).spawn()?; }
        } else {
            if quiet("reg", &["query", RUN_KEY, "/v", "clipsync"]).is_ok() {
                quiet("reg", &["delete", RUN_KEY, "/v", "clipsync", "/f"])?;
            }
            quiet("taskkill", &["/F", "/FI", "IMAGENAME eq clipsync.exe", "/FI", &not_me()])?;
        }
    } else if on {
        let unit = config_path()?.parent().unwrap().with_file_name("systemd/user/clipsync.service");
        fs::create_dir_all(unit.parent().unwrap())?;
        fs::write(&unit, format!("[Unit]\nPartOf=graphical-session.target\nAfter=graphical-session.target\n\
            [Service]\nExecStart=\"{exe}\" run\nRestart=on-failure\n[Install]\nWantedBy=graphical-session.target\n"))?;
        quiet("systemctl", &["--user", "daemon-reload"])?;
        quiet("systemctl", &["--user", "enable", "--now", "clipsync"])?;
    } else {
        quiet("systemctl", &["--user", "disable", "--now", "clipsync"])?;
    }
    sleep(Duration::from_millis(1500));
    if on && !syncing() { return Err("clipsync stopped right away; run `clipsync run` to see why".into()) }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_supabase_output() {
        let l = json!([{"id": "a", "name": "other", "status": "X"}, {"id": "b", "name": "clipsync", "status": "COMING_UP"}]);
        assert_eq!(project(&l), Some(("b".into(), "COMING_UP".into())));
        assert_eq!(project(&json!([])), None);
        let old = json!([{"name": "anon", "api_key": "o"}, {"name": "service_role", "api_key": "never"}]);
        assert_eq!(publishable_key(&old).as_deref(), Some("o"));
        let new = json!([{"name": "anon", "type": "legacy", "api_key": "o"}, {"name": "default", "type": "secret", "api_key": "never"},
            {"name": "default", "type": "publishable", "api_key": "p"}]);
        assert_eq!(publishable_key(&new).as_deref(), Some("p"));
        assert_eq!(publishable_key(&json!([{"name": "service_role", "type": "secret", "api_key": "never"}])), None);
    }
}
