//! Fingers on a tool that is worked on the canvas (draw_tool.rs, line_tool.rs): one works it as a pen or
//! the mouse does, two move the canvas and let go of what the first had taken, and two or three tapped
//! together undo and redo, as on the canvas itself.

use egui::{Context, Event, Pos2, TouchPhase};

/// How much farther than a pen a finger takes what is near it.
const COARSE: f32 = 1.7;
/// A finger alone does nothing till it has gone this far (window points) and been down this long
/// (seconds), or been down for longer still: a second may be about to land.
const STILL: f32 = 6.0;
const SOON: f64 = 0.06;
const LONG: f64 = 0.25;
/// Fingers down together no longer than this, each gone no farther than that, tapped.
const TAP: f64 = 0.3;
const DRIFT: f32 = 14.0;

#[derive(Default)]
pub struct Fingers {
    down: Vec<(egui::TouchId, Pos2)>,
    since: f64,
    far: f32,
    most: usize,
    /// The one down, or the last, is a finger and no pen.
    finger: bool,
    /// One was taken back by the system (a palm): no tap.
    taken: bool,
    /// A finger's press not acted on yet.
    waits: Option<Pos2>,
}

/// What a tool's canvas does with the pointer's press this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    /// As it is.
    Goes,
    /// Nothing yet.
    Waits,
    /// A tap there that is over already.
    Tapped(Pos2),
    /// It is two fingers': what it had taken is let go of as it was.
    Aside,
}

impl Fingers {
    /// Reads the frame's touches; undo (true) or redo where fingers were tapped together for it.
    pub fn read(&mut self, ctx: &Context) -> Option<bool> {
        let (events, now) = ctx.input(|i| {
            let touches = i.events.iter().filter(|e| matches!(e, Event::Touch { .. }));
            (touches.cloned().collect::<Vec<_>>(), i.time)
        });
        let mut tapped = None;
        if self.down.is_empty() {
            self.most = 0;
        }
        for event in events {
            let Event::Touch { id, phase, pos, .. } = event else { continue };
            match phase {
                TouchPhase::Start => {
                    if self.down.is_empty() {
                        (self.since, self.far, self.most, self.taken) = (now, 0.0, 0, false);
                    }
                    self.down.retain(|(i, _)| *i != id);
                    self.down.push((id, pos));
                    self.most = self.most.max(self.down.len());
                    self.finger = crate::pen::is_pen(id.0) != Some(true);
                }
                TouchPhase::Move => {
                    if let Some((_, from)) = self.down.iter().find(|(i, _)| *i == id) {
                        self.far = self.far.max(from.distance(pos));
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    self.taken |= phase == TouchPhase::Cancel;
                    self.down.retain(|(i, _)| *i != id);
                    let quick = now - self.since <= TAP && self.far <= DRIFT && !self.taken;
                    if self.down.is_empty() && quick && self.finger {
                        tapped = match self.most {
                            2 => Some(true),
                            3 => Some(false),
                            _ => None,
                        };
                    }
                }
            }
        }
        tapped
    }

    /// What to do with the pointer, `pressed` where its press began while it is down, `held` once the tool
    /// has acted on it.
    pub fn press(&mut self, ctx: &Context, pressed: Option<Pos2>, held: bool) -> Press {
        if self.most > 1 {
            self.waits = None;
            return Press::Aside;
        }
        let Some(from) = pressed else {
            return self.waits.take().filter(|_| !self.taken).map_or(Press::Goes, Press::Tapped);
        };
        if held || !self.finger || self.down.is_empty() {
            self.waits = None;
            return Press::Goes;
        }
        let long = ctx.input(|i| i.time) - self.since;
        if long >= LONG || long >= SOON && self.far > STILL {
            self.waits = None;
            return Press::Goes;
        }
        self.waits = Some(from);
        ctx.request_repaint();
        Press::Waits
    }

    /// Whether a press is still to be acted on.
    pub fn waiting(&self) -> bool {
        self.waits.is_some()
    }

    /// How much farther than usual a press takes what is near it.
    pub fn reach(&self) -> f32 {
        if self.finger && (!self.down.is_empty() || self.waits.is_some()) { COARSE } else { 1.0 }
    }
}
