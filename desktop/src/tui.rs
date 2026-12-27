//! `clipsync` with no arguments: one screen for pairing, syncing and adding devices.
use crate::{clip::Clip, load, qr, save, setup, wire::{Pairing, Result}};
use ratatui::{DefaultTerminal, Frame, crossterm::{event::{self, DisableBracketedPaste, EnableBracketedPaste, Event,
    KeyCode, KeyEventKind, KeyModifiers}, execute}, layout::{Constraint, Layout}, style::{Color, Style, Stylize},
    text::Text, widgets::{Block, List, ListState, Padding, Paragraph, Wrap}};
use std::{io::stdout, path::Path, process::Command, time::Duration};

/// Installing on a phone builds the app, so it needs the source folder this was built from.
const SETUP_SH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../setup.sh");

#[derive(Clone, Copy, Debug, PartialEq)]
enum Item { Join, First, Code, Phone, Sync, Quit }

enum Screen { Home, Join(String), Code(Pairing) }

#[derive(Debug, PartialEq)]
enum Action { None, Pick(Item), Pair(String), Copy }

struct App { screen: Screen, sel: usize, paired: bool, syncing: bool, can_add_phone: bool, note: String }

impl App {
    fn items(&self) -> Vec<Item> {
        if !self.paired { return vec![Item::Join, Item::First, Item::Quit] }
        let mut v = vec![Item::Code, Item::Sync];
        if self.can_add_phone { v.push(Item::Phone) }
        v.push(Item::Quit);
        v
    }

    fn label(&self, i: Item) -> &'static str {
        match i {
            Item::Join => "Pair with a device I already set up",
            Item::First => "This is my first device",
            Item::Code => "Pair another device (shows the QR code)",
            Item::Phone => "Install the app on a connected Android phone",
            Item::Sync if self.syncing => "Stop syncing, now and at login",
            Item::Sync => "Start syncing, now and at every login",
            Item::Quit => "Quit",
        }
    }

    fn key(&mut self, k: KeyCode) -> Action {
        match &mut self.screen {
            Screen::Home => {
                let n = self.items().len();
                match k {
                    KeyCode::Up | KeyCode::Char('k') => self.sel = (self.sel + n - 1) % n,
                    KeyCode::Down | KeyCode::Char('j') => self.sel = (self.sel + 1) % n,
                    KeyCode::Enter => { self.note.clear(); return Action::Pick(self.items()[self.sel]) }
                    KeyCode::Esc | KeyCode::Char('q') => return Action::Pick(Item::Quit),
                    _ => {}
                }
            }
            Screen::Join(s) => match k {
                KeyCode::Esc => self.home(),
                KeyCode::Enter if !s.trim().is_empty() => return Action::Pair(s.clone()),
                KeyCode::Backspace => { s.pop(); }
                KeyCode::Char(c) => s.push(c),
                _ => {}
            },
            Screen::Code(_) => match k {
                KeyCode::Char('c') => return Action::Copy,
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.home(),
                _ => {}
            },
        }
        Action::None
    }

    fn home(&mut self) { (self.screen, self.sel) = (Screen::Home, 0); self.note.clear() }

    fn draw(&self, f: &mut Frame) {
        let help = match self.screen {
            Screen::Home => " ↑↓ choose · Enter select · q quit ",
            Screen::Join(_) => " Enter pair · Esc back ",
            Screen::Code(_) => " c copy the text · Esc back ",
        };
        let block = Block::bordered().title(" clipsync ".bold()).title_bottom(help).padding(Padding::horizontal(1));
        let area = block.inner(f.area());
        f.render_widget(block, f.area());
        let note_height = if self.note.is_empty() { 0 } else { 3 };
        let [body, note] = Layout::vertical([Constraint::Fill(1), Constraint::Length(note_height)]).areas(area);
        f.render_widget(Paragraph::new(self.note.as_str()).fg(Color::Yellow).wrap(Wrap { trim: true }), note);
        match &self.screen {
            Screen::Home => {
                let status = match (self.paired, self.syncing) {
                    (false, _) => "Not paired yet".yellow(),
                    (true, true) => "● Syncing".green(),
                    (true, false) => "○ Paired, but not syncing".yellow(),
                };
                let [top, list] = Layout::vertical([Constraint::Length(2), Constraint::Fill(1)]).areas(body);
                f.render_widget(status, top);
                f.render_stateful_widget(
                    List::new(self.items().into_iter().map(|i| self.label(i))).highlight_symbol("> ").highlight_style(Style::new().bold().cyan()),
                    list, &mut ListState::default().with_selected(Some(self.sel)));
            }
            Screen::Join(s) => {
                // Only the length: the string is the key to the clipboard.
                let got = if s.is_empty() { "Waiting for you to paste…".into() } else { format!("{} characters (hidden)", s.chars().count()) };
                f.render_widget(Paragraph::new(format!(
                    "Paste the pairing string here. On the other device, `clipsync` > \"Pair another device\" copies it.\n\n{got}"))
                    .wrap(Wrap { trim: true }), body);
            }
            Screen::Code(p) => {
                let intro = "On a phone: scan this with the camera, copy the text, paste it into clipsync.\n\
                    On a computer: press c here and paste it there. It is the key to your clipboard, so keep it private.";
                let [top, code] = Layout::vertical([Constraint::Length(3), Constraint::Fill(1)]).areas(body);
                f.render_widget(Paragraph::new(intro).wrap(Wrap { trim: true }), top);
                match qr(&p.encode(), false).map(Text::raw) {
                    Ok(t) if t.width() <= code.width as usize && t.height() <= code.height as usize => {
                        let [spot] = Layout::horizontal([Constraint::Length(t.width() as u16)]).areas(code);
                        let [spot] = Layout::vertical([Constraint::Length(t.height() as u16)]).areas(spot);
                        // Fixed colors: cameras need dark on light, whatever the terminal's theme.
                        f.render_widget(t.style(Style::new().fg(Color::Rgb(0, 0, 0)).bg(Color::Rgb(255, 255, 255))), spot);
                    }
                    Ok(t) => f.render_widget(Paragraph::new(format!(
                        "The QR code needs a window of {}×{} characters; this one is {}×{}. Enlarge it or make the text smaller.",
                        t.width() + 4, t.height() + 5 + note_height as usize, f.area().width, f.area().height))
                        .yellow().wrap(Wrap { trim: true }), code),
                    Err(e) => f.render_widget(e.to_string(), code),
                }
            }
        }
    }
}

fn enter() -> DefaultTerminal {
    let t = ratatui::init();
    let _ = execute!(stdout(), EnableBracketedPaste);
    t
}

fn leave() {
    let _ = execute!(stdout(), DisableBracketedPaste);
    ratatui::restore();
}

/// Runs something that talks on the plain terminal, then comes back.
fn outside<T>(term: &mut DefaultTerminal, f: impl FnOnce() -> Result<T>) -> Result<T> {
    leave();
    let r = f();
    *term = enter();
    r
}

pub fn run() -> Result<()> {
    let mut term = enter();
    let r = main_loop(&mut term);
    leave();
    r
}

fn main_loop(term: &mut DefaultTerminal) -> Result<()> {
    let mut app = App { screen: Screen::Home, sel: 0, paired: load().is_ok(), syncing: setup::syncing(),
        can_add_phone: cfg!(unix) && Path::new(SETUP_SH).exists(), note: String::new() };
    // Kept open: on Linux the copied text is gone once its owner exits.
    let mut clip = None;
    loop {
        term.draw(|f| app.draw(f))?;
        if !event::poll(Duration::from_secs(3))? { app.syncing = setup::syncing(); continue }
        let action = match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) { return Ok(()) }
                app.key(k.code)
            }
            Event::Paste(t) => { if let Screen::Join(s) = &mut app.screen { s.push_str(&t) } Action::None }
            _ => Action::None,
        };
        let done: Result<()> = match action {
            // No status check here: it's slow on Windows, where a paste arrives one key at a time.
            Action::None => continue,
            Action::Pick(Item::Quit) => return Ok(()),
            Action::Pick(Item::Join) => { app.screen = Screen::Join(String::new()); Ok(()) }
            Action::Pick(Item::Code) => load().map(|p| app.screen = Screen::Code(p)),
            Action::Pick(Item::Sync) => setup::set_syncing(!app.syncing),
            Action::Pick(Item::First) => outside(term, setup::first_device).and_then(|p| pair(&mut app, p)),
            Action::Pick(Item::Phone) => outside(term, || {
                Command::new("bash").args([SETUP_SH, "phone"]).status()?;
                println!("\nPress Enter to go back to clipsync.");
                std::io::stdin().read_line(&mut String::new())?;
                Ok(())
            }).and_then(|()| load()).map(|p| app.screen = Screen::Code(p)),
            Action::Pair(s) => Pairing::decode(&s).and_then(|p| pair(&mut app, p)),
            Action::Copy => match &app.screen {
                Screen::Code(p) => copy(&mut clip, &p.encode()).map(|()| app.note = "Copied.".into()),
                _ => Ok(()),
            },
        };
        if let Err(e) = done {
            if let Screen::Join(s) = &mut app.screen { s.clear() }
            app.note = e.to_string();
        }
        app.syncing = setup::syncing();
    }
}

fn copy(clip: &mut Option<Clip>, text: &str) -> Result<()> {
    if clip.is_none() { *clip = Some(Clip::new()?) }
    clip.as_mut().unwrap().set(text, true)
}

/// Saves the pairing, starts syncing and shows the code for the next device.
fn pair(app: &mut App, p: Pairing) -> Result<()> {
    save(&p)?;
    app.paired = true;
    app.screen = Screen::Code(p);
    app.note = match setup::set_syncing(true) {
        Ok(()) => "Paired and syncing. Add your other devices with this code, or press Esc.".into(),
        Err(e) => format!("Paired, but syncing didn't start: {e}"),
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn app(paired: bool) -> App {
        App { screen: Screen::Home, sel: 0, paired, syncing: false, can_add_phone: true, note: String::new() }
    }
    fn screen(a: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| a.draw(f)).unwrap();
        t.backend().to_string()
    }

    #[test]
    fn menu_and_join() {
        let mut a = app(false);
        assert!(screen(&a, 80, 24).contains("Not paired yet"));
        assert_eq!(a.key(KeyCode::Up), Action::None);
        assert_eq!(a.key(KeyCode::Enter), Action::Pick(Item::Quit), "wraps around");
        a.screen = Screen::Join("clipsync1.SECRET".into());
        assert_eq!(a.key(KeyCode::Char('q')), Action::None, "letters are input here");
        let s = screen(&a, 80, 24);
        assert!(s.contains("17 characters") && !s.contains("SECRET"));
        assert_eq!(a.key(KeyCode::Enter), Action::Pair("clipsync1.SECRETq".into()));
        a.key(KeyCode::Esc);
        assert!(matches!(a.screen, Screen::Home));
        assert!(screen(&app(true), 80, 24).contains("Install the app"));
    }

    #[test]
    fn code_fits_or_says_so() {
        let mut a = app(true);
        a.screen = Screen::Code(Pairing { url: "https://abcdefghijklmnopqrst.supabase.co".into(),
            key: "sb_publishable_0123456789012345678901_01234567".into(), secret: "s".repeat(43) });
        assert!(screen(&a, 80, 24).contains("needs a window"));
        assert!(screen(&a, 120, 60).contains('▀'));
        assert_eq!(a.key(KeyCode::Char('c')), Action::Copy);
        screen(&a, 5, 3); // must not panic
    }
}
