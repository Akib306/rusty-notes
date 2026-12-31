//! Cache local previews by content identity. A single worker slot per cache
//! bounds concurrent CPU work even when the user rapidly changes notes.
use eframe::egui::{self, ColorImage, Context, TextureHandle};
use std::{
    collections::HashMap,
    hash::Hash,
    ops::Range,
    sync::mpsc::{self, Receiver},
};

pub struct Preview<T> {
    pub range: Range<usize>,
    pub target: T,
    pub texture: Option<TextureHandle>,
}

/// One decode at a time, off the UI thread. Drop textures on tab changes.
/// Failed or oversized images retain their original, editable Markdown.
pub struct PreviewCache<T> {
    loaded: HashMap<T, Option<TextureHandle>>,
    pending: Option<Decode<T>>,
}

struct Decode<T> {
    // Cleared when the editor leaves this document. The decoder still owns
    // the slot until it finishes, so tab switches cannot pile up decodes.
    target: Option<T>,
    result: Receiver<Option<ColorImage>>,
}

impl<T> Default for PreviewCache<T> {
    fn default() -> Self {
        Self {
            loaded: HashMap::new(),
            pending: None,
        }
    }
}

impl<T: Clone + Eq + Hash> PreviewCache<T> {
    pub fn clear(&mut self) {
        self.loaded.clear();
        if let Some(pending) = &mut self.pending {
            pending.target = None;
        }
        self.reap_discarded();
    }

    pub fn reap_discarded(&mut self) {
        if let Some(pending) = &self.pending
            && pending.target.is_none()
            && !matches!(pending.result.try_recv(), Err(mpsc::TryRecvError::Empty))
        {
            self.pending = None;
        }
    }

    pub fn load<Work>(
        &mut self,
        ctx: &Context,
        previews: &mut [Preview<T>],
        limit: usize,
        prepare: impl Fn(&T) -> Option<Work>,
    ) -> bool
    where
        Work: FnOnce() -> Option<ColorImage> + Send + 'static,
    {
        let count = limit.min(previews.len());
        let previews = &mut previews[..count];
        if let Some(pending) = &self.pending {
            match pending.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    if let Some(target) = self.pending.take().and_then(|decode| decode.target)
                        && previews.iter().any(|p| p.target == target)
                    {
                        let texture = result.ok().flatten().map(|image| {
                            ctx.load_texture("note preview", image, egui::TextureOptions::LINEAR)
                        });
                        self.loaded.insert(target, texture);
                    }
                }
            }
        }
        self.loaded
            .retain(|target, _| previews.iter().any(|p| p.target == *target));
        let mut changed = false;
        for preview in previews.iter_mut() {
            if preview.texture.is_some() {
                continue;
            }
            let target = &preview.target;
            if let Some(texture) = self.loaded.get(target) {
                changed |= texture.is_some();
                preview.texture.clone_from(texture);
            } else if self.pending.is_none() {
                let Some(work) = prepare(target) else {
                    self.loaded.insert(target.clone(), None);
                    continue;
                };
                let (tx, rx) = mpsc::sync_channel(1);
                self.pending = Some(Decode {
                    target: Some(target.clone()),
                    result: rx,
                });
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(work());
                    ctx.request_repaint();
                });
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_switch_discards_stale_image_and_waits_for_its_decoder() {
        let ctx = Context::default();
        let mut pictures = [Preview {
            range: 0..10,
            target: String::from("picture.png"),
            texture: None,
        }];
        let (tx, rx) = mpsc::sync_channel(1);
        let mut previews = PreviewCache {
            pending: Some(Decode {
                target: Some(pictures[0].target.clone()),
                result: rx,
            }),
            ..Default::default()
        };
        previews.clear();
        let missing = |_: &str| None::<fn() -> Option<ColorImage>>;
        assert!(!previews.load(&ctx, &mut pictures, 16, |target| missing(target)));
        assert!(previews.pending.is_some());
        assert!(previews.loaded.is_empty());

        tx.send(Some(ColorImage::filled([1, 1], egui::Color32::RED)))
            .unwrap();
        previews.reap_discarded();
        assert!(previews.pending.is_none());
        assert!(!previews.load(&ctx, &mut pictures, 16, |target| missing(target)));
        assert!(pictures[0].texture.is_none());

        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Some(ColorImage::filled([1, 1], egui::Color32::BLUE)))
            .unwrap();
        previews.pending = Some(Decode {
            target: Some(pictures[0].target.clone()),
            result: rx,
        });
        assert!(previews.load(&ctx, &mut pictures, 16, |target| missing(target)));
        assert!(pictures[0].texture.is_some());
        assert!(!previews.load(&ctx, &mut pictures, 16, |target| missing(target)));
    }
}
