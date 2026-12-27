//! Optics owns one application loop and one graphics device per process.
//! Run the same Arca binary for the second toplevel. Send the browser size
//! once, followed by selection and theme updates. It returns navigation
//! requests, never file operations.
use arca_engine::config::ThemeMode;
use optics_app::Application;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::{fd::OwnedFd, unix::net::UnixStream};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};

pub(super) enum Event {
    Step(i64),
    Closed,
    Failed,
}

pub(super) struct Window {
    stream: UnixStream,
    path: String,
    theme: ThemeMode,
    pub events: Receiver<Event>,
}

impl Window {
    pub fn open(path: &str, theme: ThemeMode) -> io::Result<Self> {
        // Closing this endpoint (including browser process exit) delivers EOF
        // to the preview. No filesystem socket or path on the command line.
        let (stream, input) = UnixStream::pair()?;
        stream.set_nonblocking(true)?;
        let (tx, events) = mpsc::channel();
        let mut window = Self {
            stream,
            path: String::new(),
            theme,
            events,
        };
        if let Some((w, h)) = Application::geometry() {
            write_viewport(&mut window.stream, w, h)?;
        }
        window.update(path, theme)?;
        std::thread::Builder::new()
            .name("arca-preview".into())
            .spawn(move || {
                let event = match supervise(input, &tx) {
                    Ok(()) => Event::Closed,
                    Err(error) => {
                        log::warn!("Quick Look window unavailable: {error}");
                        Event::Failed
                    }
                };
                notify(&tx, event);
            })?;
        Ok(window)
    }

    pub fn showing(&self, path: &str, theme: ThemeMode) -> bool {
        self.path == path && self.theme == theme
    }

    pub fn update(&mut self, path: &str, theme: ThemeMode) -> io::Result<()> {
        if self.showing(path, theme) {
            return Ok(());
        }
        let mode = match theme {
            ThemeMode::Dark => 'D',
            ThemeMode::Light => 'L',
            ThemeMode::System => 'S',
        };
        // Unix filenames may contain line breaks, but never a NUL. If a
        // stalled viewer exhausts the buffer, fall back without blocking UI.
        self.stream
            .write_all(format!("{mode}{path}\0").as_bytes())?;
        self.path = path.into();
        self.theme = theme;
        Ok(())
    }
}

fn notify(tx: &Sender<Event>, event: Event) {
    if tx.send(event).is_ok() {
        let _ = Application::post(|| {});
    }
}

fn supervise(input: UnixStream, tx: &Sender<Event>) -> io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--preview-stdio")
        .stdin(Stdio::from(OwnedFd::from(input)))
        .stdout(Stdio::piped())
        .spawn()?;
    let output = BufReader::new(child.stdout.take().expect("piped preview output"));
    for line in output.lines().map_while(Result::ok) {
        match line.as_str() {
            "previous" => notify(tx, Event::Step(-1)),
            "next" => notify(tx, Event::Step(1)),
            _ => {}
        }
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(status.to_string()));
    }
    Ok(())
}

// Optional startup hint, separate from the NUL-terminated path records.
// Only the viewer reads the file to decide what size to request.
fn write_viewport(out: &mut impl Write, w: i32, h: i32) -> io::Result<()> {
    out.write_all(b"V")?;
    out.write_all(&w.to_le_bytes())?;
    out.write_all(&h.to_le_bytes())
}

pub(super) fn read_viewport(input: &mut impl BufRead) -> io::Result<Option<(f32, f32)>> {
    if input.fill_buf()?.first() != Some(&b'V') {
        return Ok(None);
    }
    input.consume(1);
    let mut w = [0; 4];
    let mut h = [0; 4];
    input.read_exact(&mut w)?;
    input.read_exact(&mut h)?;
    let (w, h) = (i32::from_le_bytes(w), i32::from_le_bytes(h));
    Ok((w > 0 && h > 0).then_some((w as f32, h as f32)))
}

pub(super) fn read_request(input: &mut impl BufRead) -> io::Result<Option<(String, ThemeMode)>> {
    let mut bytes = Vec::new();
    if input.take(64 * 1024).read_until(0, &mut bytes)? == 0 {
        return Ok(None);
    }
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid Quick Look request");
    if bytes.pop() != Some(0) || bytes.len() < 2 {
        return Err(invalid());
    }
    let mode = match bytes[0] {
        b'D' => ThemeMode::Dark,
        b'L' => ThemeMode::Light,
        b'S' => ThemeMode::System,
        _ => return Err(invalid()),
    };
    let path = std::str::from_utf8(&bytes[1..]).map_err(|_| invalid())?;
    Ok(Some((path.to_owned(), mode)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_and_window_follow_one_selection_until_the_viewer_closes() {
        use crate::test_support::{fixture, press, settle};
        use optics_ui::{Ui, key};
        let (_dir, mut app) = fixture();
        app.state.override_view_mode(arca_engine::ViewMode::List);
        app.state.select_visible(0);
        let (stream, input) = UnixStream::pair().unwrap();
        input.set_nonblocking(true).unwrap();
        let mut reader = BufReader::new(input);
        let (tx, events) = mpsc::channel();
        app.preview.windowed = true;
        app.preview.target_open = true;
        app.preview.window = Some(Window {
            stream,
            path: app.state.selected_path().unwrap(),
            theme: app.state.theme,
            events,
        });
        let mut ui = Ui::headless().unwrap();
        press(&mut app, &mut ui, key::RIGHT, 0);
        assert_eq!(app.state.selected_entry_names(), ["a.txt"]);
        assert_eq!(
            read_request(&mut reader).unwrap().unwrap().0,
            app.state.selected_path().unwrap()
        );
        assert!(!app.preview.modal() && app.preview.data.is_none());
        tx.send(Event::Step(-1)).unwrap();
        settle(&mut app, &mut ui);
        assert_eq!(app.state.selected_entry_names(), ["sub"]);
        assert_eq!(
            read_request(&mut reader).unwrap().unwrap().0,
            app.state.selected_path().unwrap()
        );
        tx.send(Event::Closed).unwrap();
        settle(&mut app, &mut ui);
        assert!(!app.preview.target_open);
        assert!(app.preview.window.is_none());
        assert_eq!(app.state.selected_entry_names(), ["sub"]);
        // A parallel test can fork with the socket open until exec closes
        // its copy. Bound the wait for EOF after verifying the local close.
        reader.get_ref().set_nonblocking(false).unwrap();
        reader
            .get_ref()
            .set_read_timeout(Some(std::time::Duration::from_secs(1)))
            .unwrap();
        assert_eq!(read_request(&mut reader).unwrap(), None);
    }

    #[test]
    fn optional_opening_size_leaves_selection_messages_intact() {
        let mut startup = Vec::new();
        write_viewport(&mut startup, 999, 665).unwrap();
        startup.extend_from_slice(b"D/image.jpg\0S/doc.txt\0");
        let mut input = startup.as_slice();
        assert_eq!(read_viewport(&mut input).unwrap(), Some((999., 665.)));
        assert_eq!(read_request(&mut input).unwrap().unwrap().0, "/image.jpg");
        assert_eq!(read_viewport(&mut input).unwrap(), None);
        assert_eq!(read_request(&mut input).unwrap().unwrap().0, "/doc.txt");
        assert!(read_viewport(&mut &b"V\0"[..]).is_err());
    }

    #[test]
    fn paths_can_contain_line_breaks_and_eof_closes_the_viewer() {
        let (stream, input) = UnixStream::pair().unwrap();
        let mut window = Window {
            stream,
            path: String::new(),
            theme: ThemeMode::System,
            events: mpsc::channel().1,
        };
        let name = "/tmp/画\nnext.jpeg";
        window.update(name, ThemeMode::Dark).unwrap();
        window.update(name, ThemeMode::Dark).unwrap();
        window.update(name, ThemeMode::Light).unwrap();
        drop(window);
        let mut reader = BufReader::new(input);
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            assert_eq!(
                read_request(&mut reader).unwrap(),
                Some((name.into(), theme))
            );
        }
        assert_eq!(read_request(&mut reader).unwrap(), None);
        assert!(read_request(&mut &b"D/tmp/truncated"[..]).is_err());
    }
}
