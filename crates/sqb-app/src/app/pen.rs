//! How hard a pen is pressed down. The window tells that on some systems only, so the
//! others are asked here.

use std::sync::atomic::{AtomicU32, Ordering};

use eframe::egui::{Event, TouchPhase};

/// What the system has said last, as the bits of a number from 0 to 1. There is none
/// if it was not about a pen.
static SAID: AtomicU32 = AtomicU32::new(NONE);
const NONE: u32 = f32::NAN.to_bits();

/// Notes what the system says about a press or movement.
#[cfg(any(target_os = "macos", target_arch = "wasm32", test))]
pub(crate) fn say(pressure: Option<f32>) {
    let bits = pressure.map_or(NONE, |pressure| pressure.clamp(0.0, 1.0).to_bits());
    SAID.store(bits, Ordering::Relaxed);
}

fn said() -> Option<f32> {
    Some(f32::from_bits(SAID.load(Ordering::Relaxed))).filter(|pressure| !pressure.is_nan())
}

/// The pen, as far as there is one.
#[derive(Clone, Copy, Default)]
pub(super) struct Pen {
    /// From 0 to 1. Kept when it is lifted, as strokes end a moment later.
    pressure: Option<f32>,
    /// Whether there has been any since the start.
    known: bool,
    /// Whether something touches the screen, which then also counts as a mouse.
    touches: bool,
}

impl Pen {
    /// Follows what has happened since the last picture of the window.
    pub(super) fn follow(&mut self, events: &[Event]) {
        self.follow_with(events, said());
    }

    fn follow_with(&mut self, events: &[Event], said: Option<f32>) {
        let (mut touched, mut pressed) = (self.touches, false);
        for event in events {
            match event {
                Event::Touch { phase, force, .. } => {
                    touched = true;
                    self.touches = matches!(phase, TouchPhase::Start | TouchPhase::Move);
                    // Nothing at all is what fingers and mice say, too.
                    let force = force.filter(|force| *force > 0.0);
                    self.known |= force.is_some();
                    match phase {
                        // Pens may begin with that, and must not leave a blot then.
                        TouchPhase::Start => self.pressure = force.or(self.known.then_some(0.0)),
                        TouchPhase::Move => self.pressure = force.or(self.pressure),
                        TouchPhase::End | TouchPhase::Cancel => {}
                    }
                }
                Event::PointerButton { pressed: true, .. } => pressed = true,
                _ => {}
            }
        }
        if touched {
            return;
        }
        if said.is_some() {
            (self.pressure, self.known) = (said, true);
        } else if pressed {
            self.pressure = None;
        }
    }

    pub(super) fn pressure(&self) -> Option<f32> {
        self.pressure
    }

    pub(super) fn is_known(&self) -> bool {
        self.known
    }
}

/// Has the system say how hard pens are pressed, from now on.
#[cfg(target_os = "macos")]
pub(super) fn watch() {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventSubtype, NSEventType};

    let mask = NSEventMask::LeftMouseDown
        | NSEventMask::LeftMouseDragged
        | NSEventMask::RightMouseDown
        | NSEventMask::RightMouseDragged
        | NSEventMask::TabletPoint;
    let look = RcBlock::new(|event: NonNull<NSEvent>| {
        // SAFETY: the system hands over an event that is there until this returns.
        let about = unsafe { event.as_ref() };
        // Only events of the mouse have that kind of subtype.
        let is_pen = about.r#type() == NSEventType::TabletPoint || about.subtype() == NSEventSubtype::TabletPoint;
        say(is_pen.then(|| about.pressure()));
        event.as_ptr()
    });
    // SAFETY: the same event is returned, so it goes where it would have gone.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &look) };
    // For as long as the app runs.
    std::mem::forget(monitor);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Modifiers, PointerButton, Pos2, TouchDeviceId, TouchId};

    use super::*;

    fn touch(phase: TouchPhase, force: Option<f32>) -> Event {
        Event::Touch { device_id: TouchDeviceId(0), id: TouchId(0), phase, pos: Pos2::ZERO, force }
    }

    fn press() -> Event {
        Event::PointerButton { pos: Pos2::ZERO, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }
    }

    #[test]
    fn touches_say_how_hard() {
        let mut pen = Pen::default();
        // Fingers.
        pen.follow_with(&[touch(TouchPhase::Start, None), press()], None);
        pen.follow_with(&[touch(TouchPhase::Move, Some(0.0))], None);
        assert_eq!((pen.pressure(), pen.is_known()), (None, false));
        pen.follow_with(&[touch(TouchPhase::Start, Some(0.25)), press()], None);
        assert_eq!((pen.pressure(), pen.is_known()), (Some(0.25), true));
        pen.follow_with(&[touch(TouchPhase::Move, Some(0.5)), touch(TouchPhase::Move, Some(0.75))], None);
        pen.follow_with(&[], None);
        pen.follow_with(&[touch(TouchPhase::End, None)], None);
        assert_eq!(pen.pressure(), Some(0.75));
        // The next time it begins lightly, whether that is said or not.
        pen.follow_with(&[touch(TouchPhase::Start, None), press()], None);
        assert_eq!(pen.pressure(), Some(0.0));
        // A mouse has none.
        pen.follow_with(&[touch(TouchPhase::End, None)], None);
        pen.follow_with(&[press()], None);
        assert_eq!(pen.pressure(), None);
    }

    #[test]
    fn the_system_says_how_hard() {
        say(Some(1.5));
        assert_eq!(said(), Some(1.0));
        say(None);
        assert_eq!(said(), None);
        let mut pen = Pen::default();
        pen.follow_with(&[press()], Some(0.3));
        assert_eq!((pen.pressure(), pen.is_known()), (Some(0.3), true));
        pen.follow_with(&[press()], None);
        assert_eq!(pen.pressure(), None);
    }
}
