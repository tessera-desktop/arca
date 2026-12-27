//! Inline Quick Look audio. Opening the file, probing the codec, opening the
//! default output and tearing it down all happen off the UI thread. Rodio
//! streams samples on demand instead of decoding the entire track up front.

use std::fs::File;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;

use rodio::{Decoder, DeviceSinkBuilder, Player, Source};

struct Track {
    player: Arc<Player>,
    duration: Option<Duration>,
}

pub(crate) struct AudioPreview {
    path: String,
    paused: bool,
    track: Option<Track>,
    events: Receiver<Result<Track, String>>,
    // Disconnecting this channel releases the output device on the worker.
    _keep_alive: Sender<()>,
}

impl AudioPreview {
    pub(crate) fn start(path: &str) -> Result<Self, String> {
        let (send, events) = mpsc::channel();
        let (keep_alive, closed) = mpsc::channel();
        let file_path = path.to_owned();
        std::thread::Builder::new()
            .name("arca-audio".into())
            .spawn(move || {
                if let Err(error) = stream(&file_path, &send, closed) {
                    notify(&send, Err(format!("Cannot preview audio: {error}")));
                }
            })
            .map_err(|error| format!("Cannot start audio preview: {error}"))?;
        Ok(Self {
            path: path.to_owned(),
            paused: false,
            track: None,
            events,
            _keep_alive: keep_alive,
        })
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    pub(crate) fn paused(&self) -> bool {
        self.paused
    }

    pub(crate) fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if let Some(track) = &self.track {
            if self.paused {
                track.player.pause();
            } else {
                track.player.play();
            }
        }
    }

    /// Returns false at EOF. Drop the preview on EOF, error or dismissal.
    pub(crate) fn poll(&mut self) -> Result<bool, String> {
        match self.events.try_recv() {
            Ok(event) => {
                let track = event?;
                if !self.paused {
                    track.player.play();
                }
                self.track = Some(track);
            }
            Err(TryRecvError::Disconnected) => return Err("Audio preview stopped".into()),
            Err(TryRecvError::Empty) => {}
        }
        Ok(self
            .track
            .as_ref()
            .is_none_or(|track| !track.player.empty()))
    }

    /// Measure played samples, so pausing or a slow decoder cannot advance
    /// the progress ring. Some streams have no duration in their headers.
    pub(crate) fn progress(&self) -> f32 {
        let Some(track) = &self.track else {
            return 0.0;
        };
        let Some(duration) = track.duration.filter(|d| !d.is_zero()) else {
            return 0.0;
        };
        (track.player.get_pos().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
    }
}

fn wake_ui() {
    let _ = optics_app::Application::post(|| {});
}

fn notify(events: &Sender<Result<Track, String>>, event: Result<Track, String>) {
    if events.send(event).is_ok() {
        wake_ui();
    }
}

fn stream(
    path: &str,
    events: &Sender<Result<Track, String>>,
    closed: Receiver<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Never open a FIFO or device that happens to have a music extension.
    if !std::fs::metadata(path)?.is_file() {
        return Err("Not a regular file".into());
    }
    let decoder = Decoder::try_from(File::open(path)?)?;
    let duration = decoder.total_duration();
    if matches!(closed.try_recv(), Err(TryRecvError::Disconnected)) {
        return Ok(());
    }
    let errors = events.clone();
    let mut sink = DeviceSinkBuilder::from_default_device()?
        .with_error_callback(move |error| {
            notify(&errors, Err(format!("Audio output failed: {error}")));
        })
        .open_sink_or_fallback()?;
    sink.log_on_drop(false);
    let player = Arc::new(Player::connect_new(sink.mixer()));
    // Start only when the UI accepts this track. Switching files or closing
    // Quick Look mid-load must never play even a fragment of a stale track.
    player.pause();
    player.append(decoder);
    notify(
        events,
        Ok(Track {
            player: player.clone(),
            duration,
        }),
    );
    // A progress ring doesn't need a continuous window animation. A dropped
    // preview wakes recv_timeout immediately, including during pause.
    while let Err(RecvTimeoutError::Timeout) = closed.recv_timeout(Duration::from_millis(150)) {
        if !player.is_paused() || player.empty() {
            wake_ui();
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn pending_track(path: String) -> (AudioPreview, impl Send) {
    let (send, events) = mpsc::channel();
    let (keep_alive, _) = mpsc::channel();
    (
        AudioPreview {
            path,
            paused: false,
            track: None,
            events,
            _keep_alive: keep_alive,
        },
        send,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ScratchDir;

    #[test]
    fn decoded_audio_tracks_progress_pause_completion_and_drop_without_a_device() {
        // One second of unsigned 8-bit mono PCM at 8000 Hz.
        let mut wav = b"RIFF\x64\x1f\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x40\x1f\0\0".to_vec();
        wav.resize(44 + 8000, 128);
        let decoder = Decoder::try_from(std::io::Cursor::new(wav)).unwrap();
        let duration = decoder.total_duration();
        assert_eq!(duration, Some(Duration::from_secs(1)));
        let (player, mut output) = Player::new();
        player.pause();
        player.append(decoder);

        let (send, events) = mpsc::channel();
        let (keep_alive, closed) = mpsc::channel();
        let mut preview = AudioPreview {
            path: "song.wav".into(),
            paused: false,
            track: None,
            events,
            _keep_alive: keep_alive,
        };
        assert!(preview.poll().unwrap());
        preview.toggle_pause();
        send.send(Ok(Track {
            player: Arc::new(player),
            duration,
        }))
        .unwrap();
        assert!(preview.poll().unwrap());
        assert!(preview.paused());
        output.by_ref().take(1000).for_each(drop);
        assert_eq!(preview.progress(), 0.0);

        preview.toggle_pause();
        output.by_ref().take(4000).for_each(drop);
        assert!((preview.progress() - 0.5).abs() < 0.02);
        output.by_ref().take(4500).for_each(drop);
        assert!(!preview.poll().unwrap());
        drop(preview);
        assert_eq!(closed.try_recv(), Err(TryRecvError::Disconnected));
    }

    #[test]
    fn broken_file_reports_an_error_before_opening_an_output_device() {
        let dir = ScratchDir::new("arca-audio");
        let path = dir.join("broken.mp3");
        std::fs::write(&path, b"not an audio file").unwrap();
        let preview = AudioPreview::start(path.to_str().unwrap()).unwrap();
        assert_eq!(preview.path(), path.to_str().unwrap());
        let event = preview.events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(event, Err(error) if error.contains("Cannot preview audio")));
    }
}
