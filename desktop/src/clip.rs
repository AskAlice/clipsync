//! System clipboard. `poll` returns new text the user copied, and never text we `set`.

#[cfg(target_os = "macos")]
mod imp {
    use objc2::{rc::Retained, runtime::NSObjectProtocol, sel};
    use objc2_app_kit::{NSPasteboard, NSPasteboardAccessBehavior, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    // nspasteboard.org markers that password managers put on secrets.
    const PRIVATE: [&str; 3] = [
        "org.nspasteboard.ConcealedType",
        "org.nspasteboard.TransientType",
        "com.agilebits.onepassword",
    ];

    pub struct Clip { pb: Retained<NSPasteboard>, seen: isize }

    impl Clip {
        pub fn new() -> crate::Result<Self> {
            let pb = NSPasteboard::generalPasteboard();
            // macOS 15.4+ can ask or refuse when an app reads the clipboard by itself.
            if pb.respondsToSelector(sel!(accessBehavior))
                && matches!(pb.accessBehavior(), NSPasteboardAccessBehavior::Ask | NSPasteboardAccessBehavior::AlwaysDeny)
            {
                eprintln!("macOS may block copies from this Mac. Allow clipsync in System Settings > Privacy & Security > Paste from Other Apps.");
            }
            Ok(Self::with(pb))
        }

        fn with(pb: Retained<NSPasteboard>) -> Self {
            let seen = pb.changeCount();
            Self { pb, seen }
        }

        pub fn poll(&mut self) -> Option<String> {
            let n = self.pb.changeCount();
            if n == self.seen { return None }
            self.seen = n;
            let types = self.pb.types()?;
            if types.iter().any(|t| PRIVATE.contains(&t.to_string().as_str())) { return None }
            let s = self.pb.stringForType(unsafe { NSPasteboardTypeString })?;
            Some(s.to_string())
        }

        pub fn set(&mut self, text: &str, secret: bool) -> crate::Result<()> {
            self.pb.clearContents();
            let ok = self.pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
            if secret {
                self.pb.setString_forType(&NSString::from_str(""), &NSString::from_str(PRIVATE[0]));
            }
            self.seen = self.pb.changeCount();
            if ok { Ok(()) } else { Err("macOS refused the clipboard write".into()) }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // Uses private pasteboards, so running tests doesn't touch the real clipboard.
        #[test]
        fn sees_others_not_itself_and_skips_secrets() {
            let pb = NSPasteboard::pasteboardWithUniqueName();
            let mut a = Clip::with(pb.clone());
            let mut b = Clip::with(pb);
            assert_eq!(a.poll(), None);
            a.set("héllo", false).unwrap();
            assert_eq!(a.poll(), None, "own write must not echo");
            assert_eq!(b.poll().as_deref(), Some("héllo"));
            assert_eq!(b.poll(), None);
            a.set("123456", true).unwrap();
            assert_eq!(b.poll(), None, "concealed text must not sync");
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use arboard::{Clipboard, SetExtLinux};

    // X11 and Wayland have no change counter, so compare text. The Clipboard must stay
    // alive: on Linux the process that copied is the one that serves pastes.
    pub struct Clip { cb: Clipboard, seen: Option<String> }

    impl Clip {
        pub fn new() -> crate::Result<Self> {
            let mut cb = Clipboard::new()?;
            let seen = cb.get_text().ok();
            Ok(Self { cb, seen })
        }

        // ponytail: password-manager hints aren't checked on Linux because arboard can't
        // read them. Upgrade path: query the x-kde-passwordManagerHint target.
        pub fn poll(&mut self) -> Option<String> {
            let t = self.cb.get_text().ok()?;
            if self.seen.as_ref() == Some(&t) { return None }
            self.seen = Some(t.clone());
            Some(t)
        }

        pub fn set(&mut self, text: &str, secret: bool) -> crate::Result<()> {
            let s = self.cb.set();
            let s = if secret { s.exclude_from_history() } else { s };
            s.text(text)?;
            self.seen = Some(text.into());
            Ok(())
        }
    }
}

#[cfg(windows)]
mod imp {
    use clipboard_win::{Clipboard, options::DoClear, raw};

    // Markers that password managers put on secrets. The first two count when present, the
    // other two when set to 0.
    const PRIVATE: [&str; 2] = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"];
    const PRIVATE_IF_ZERO: [&str; 2] = ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"];

    fn format(name: &str) -> crate::Result<u32> {
        Ok(raw::register_format(name).ok_or("could not register a clipboard format")?.get())
    }

    fn seq() -> u32 { raw::seq_num().map_or(0, |n| n.get()) }

    fn open() -> crate::Result<Clipboard> {
        Clipboard::new_attempts(10).map_err(|e| format!("clipboard is busy: {e}").into())
    }

    pub struct Clip { seen: u32, private: [u32; 2], private_if_zero: [u32; 2] }

    impl Clip {
        pub fn new() -> crate::Result<Self> {
            Ok(Self {
                seen: seq(),
                private: [format(PRIVATE[0])?, format(PRIVATE[1])?],
                private_if_zero: [format(PRIVATE_IF_ZERO[0])?, format(PRIVATE_IF_ZERO[1])?],
            })
        }

        pub fn poll(&mut self) -> Option<String> {
            if seq() == self.seen { return None }
            // Another app may hold the clipboard; leave `seen` alone so the next poll retries.
            let _open = open().ok()?;
            self.seen = seq();
            if self.private.iter().any(|f| raw::is_format_avail(*f)) { return None }
            for f in self.private_if_zero {
                let mut v = Vec::new();
                // Unreadable counts as private.
                if raw::is_format_avail(f) && (raw::get_vec(f, &mut v).is_err() || v.iter().all(|b| *b == 0)) { return None }
            }
            let mut text = Vec::new();
            raw::get_string(&mut text).ok()?;
            // Other systems would show Windows line endings as blank lines or stray characters.
            Some(String::from_utf8(text).ok()?.replace("\r\n", "\n"))
        }

        pub fn set(&mut self, text: &str, secret: bool) -> crate::Result<()> {
            let r = self.write(text, secret);
            // Read after closing, and even on failure, so a partial write isn't sent back.
            self.seen = seq();
            r
        }

        fn write(&self, text: &str, secret: bool) -> crate::Result<()> {
            let _open = open()?;
            raw::set_string_with(text, DoClear).map_err(|e| format!("Windows refused the clipboard write: {e}"))?;
            if secret {
                for f in [self.private[0], self.private_if_zero[0], self.private_if_zero[1]] {
                    raw::set_without_clear(f, &0u32.to_ne_bytes()).map_err(|e| format!("could not mark the code as private: {e}"))?;
                }
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // Replaces the clipboard of the session it runs in. Over SSH that isn't the desktop's.
        #[test]
        fn sees_others_not_itself_and_skips_secrets() {
            let mut a = Clip::new().unwrap();
            let mut b = Clip::new().unwrap();
            assert_eq!(a.poll(), None);
            a.set("héllo 👋\r\nx", false).unwrap();
            assert_eq!(a.poll(), None, "own write must not echo");
            assert_eq!(b.poll().as_deref(), Some("héllo 👋\nx"));
            assert_eq!(b.poll(), None);
            a.set("123456", true).unwrap();
            assert_eq!(b.poll(), None, "concealed text must not sync");
            for (f, v, private) in [(a.private[1], 1u32, true), (a.private_if_zero[0], 0, true),
                                    (a.private_if_zero[1], 0, true), (a.private_if_zero[1], 1, false)] {
                a.set("pw", false).unwrap();
                { let _o = open().unwrap(); raw::set_without_clear(f, &v.to_ne_bytes()).unwrap(); }
                assert_eq!(b.poll().is_none(), private);
            }
        }
    }
}

pub use imp::Clip;
