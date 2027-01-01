//! How far long work is, and stopping it halfway.

use std::{
    cell::RefCell,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

/// Shared between the thread that works and the one that shows how far it is.
#[derive(Clone, Debug, Default)]
pub struct Progress(Arc<State>);

#[derive(Debug, Default)]
struct State {
    /// The bits of a number up to 1. Nothing is known as long as it is 0.
    done: AtomicU32,
    stopped: AtomicBool,
}

thread_local! {
    static WATCHED: RefCell<Option<Progress>> = const { RefCell::new(None) };
}

impl Progress {
    /// Keeps track of what `work` does, as far as that counts its steps, which
    /// writing animations, sheets and series and reading sprites do. Once it is
    /// stopped, whatever comes out is not complete and has to be thrown away.
    pub fn watch<T>(&self, work: impl FnOnce() -> T) -> T {
        /// Also if the work panics.
        struct Before(Option<Progress>);
        impl Drop for Before {
            fn drop(&mut self) {
                WATCHED.set(self.0.take());
            }
        }
        let _before = Before(WATCHED.replace(Some(self.clone())));
        work()
    }

    /// Asks the work to end soon.
    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.stopped.load(Ordering::Relaxed)
    }

    /// How much is done, from 0 to 1, if that is known.
    pub fn done(&self) -> Option<f32> {
        let done = f32::from_bits(self.0.done.load(Ordering::Relaxed));
        (done > 0.0).then_some(done)
    }
}

/// Goes through steps that are some part of the watched work, until it is stopped.
/// Without anyone who watches, it is just the steps.
pub fn counted<I: ExactSizeIterator>(steps: I, part: Range<f32>) -> impl Iterator<Item = I::Item> {
    let watched = WATCHED.with_borrow(Clone::clone);
    let count = steps.len() as f32;
    steps.enumerate().map_while(move |(index, step)| {
        if let Some(progress) = &watched {
            if progress.is_stopped() {
                return None;
            }
            let done = part.start + (part.end - part.start) * index as f32 / count;
            progress.0.done.store(done.to_bits(), Ordering::Relaxed);
        }
        Some(step)
    })
}

/// Whether the watched work should end.
pub(crate) fn is_stopped() -> bool {
    WATCHED.with_borrow(|watched| watched.as_ref().is_some_and(Progress::is_stopped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AnimationOptions, Document, GifOptions, ImageFormat, SheetOptions, Sprite, decode_aseprite, encode_aseprite, encode_gif,
    };

    fn animation() -> Sprite {
        let mut doc = Document::from_sprite(Sprite::new(8, 8));
        (0..7).for_each(|_| doc.add_frame(false));
        doc.sprite().clone()
    }

    #[test]
    fn steps_are_counted_until_it_is_stopped() {
        assert_eq!(counted(0..3, 0.0..1.0).count(), 3);
        let progress = Progress::default();
        assert_eq!(progress.done(), None);
        let taken = progress.watch(|| {
            let mut seen = Vec::new();
            for step in counted(0..4, 0.5..1.0) {
                seen.push(progress.done().unwrap());
                if step == 2 {
                    progress.stop();
                }
            }
            seen
        });
        assert_eq!(taken, [0.5, 0.625, 0.75]);
        // Nothing else is affected.
        assert!(!is_stopped());
        assert_eq!(counted(0..3, 0.0..1.0).count(), 3);
    }

    #[test]
    fn watching_changes_nothing_and_stopping_is_safe() {
        let sprite = animation();
        let order: Vec<usize> = (0..8).collect();
        let bytes = encode_aseprite(&sprite);
        let work = || {
            let gif = encode_gif(&sprite, &order, &GifOptions::default());
            let others = [ImageFormat::Apng, ImageFormat::WebP, ImageFormat::Flic, ImageFormat::Ico];
            let others = others.map(|format| format.export_animation(&sprite, &order, &AnimationOptions::default()).ok());
            let sheet = sprite.sheet(&SheetOptions::default()).ok().map(|sheet| sheet.image());
            (gif, others, sheet, decode_aseprite(&bytes).ok().map(|loaded| encode_aseprite(&loaded.sprite)))
        };
        let progress = Progress::default();
        let (alone, watched) = (work(), progress.watch(work));
        assert!(alone == watched && alone.3.as_ref() == Some(&bytes));
        assert!(progress.done().is_some_and(|done| done < 1.0));
        progress.stop();
        assert!(progress.watch(work).3.is_none());
    }
}
