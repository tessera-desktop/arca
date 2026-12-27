//! One Quick Look texture, independent of the listing's thumbnail preference.
//! Coalesce arrow-key navigation, and discard stale decodes via a reply
//! channel owned only by the current request.
use super::{Thumb, UploadedThumb, upload};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

type Request = (String, Sender<Option<Thumb>>);

#[derive(Default)]
pub(crate) struct Picture {
    pub(crate) device: Option<optics_ui::gfx::Device>,
    worker: Option<Sender<Request>>,
    current: Option<String>,
    pending: Option<Receiver<Option<Thumb>>>,
    image: Option<UploadedThumb>,
}

impl Picture {
    pub fn clear(&mut self) {
        self.pending = None;
        self.current = None;
        self.image = None;
    }

    pub fn get(&mut self, path: &str) -> Result<&UploadedThumb, &'static str> {
        if self.current.as_deref() != Some(path) {
            self.clear();
            self.current = Some(path.to_owned());
            if self.worker.is_none() {
                let (send, requests) = mpsc::channel::<Request>();
                std::thread::Builder::new()
                    .name("arca-picture".into())
                    .spawn(move || {
                        while let Ok(first) = requests.recv() {
                            let (path, reply) = requests.try_iter().last().unwrap_or(first);
                            let pixels = arca_engine::thumbs::decode_preview(path.as_ref());
                            if reply.send(pixels).is_ok() {
                                let _ = optics_app::Application::post(|| {});
                            }
                        }
                    })
                    .map_err(|_| "Cannot start image preview")?;
                self.worker = Some(send);
            }
            let (reply, pending) = mpsc::channel();
            if self
                .worker
                .as_ref()
                .unwrap()
                .send((path.to_owned(), reply))
                .is_err()
            {
                self.worker = None;
                return Err("Cannot start image preview");
            }
            self.pending = Some(pending);
        }
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Err(TryRecvError::Empty) => return Err("Loading image…"),
                Ok(Some(pixels)) => {
                    self.image = self.device.as_ref().and_then(|dev| upload(dev, &pixels))
                }
                _ => {}
            }
            self.pending = None;
        }
        self.image.as_ref().ok_or("Image preview unavailable")
    }
}
