//! One view build: the model plus what every view of the build shares.
//!
//! The Tab index of a control is its place in `focus::order`, and the order is
//! a function of the whole model (the sidebar view clones every row). A view
//! that asked for it on its own would rebuild the order once per control, so
//! one build of a window with N tasks would cost N times N. [`Build`] makes
//! the order once, when the build starts, and gives each view the index it
//! asks for from a map. The order itself is still the model's (`focus::order`
//! joins the model's two lists); this only remembers where each stop is.
//!
//! A `Build` derefs to the [`ShellModel`] it was made from, so a view reads
//! `b.state`, `b.filter` and so on as before.

use std::collections::HashMap;
use std::ops::Deref;

use crate::focus::{self, Stop};
use crate::model::ShellModel;

/// The model and the Tab index of every stop, made once per view build.
#[derive(Debug)]
pub struct Build<'a> {
    model: &'a ShellModel,
    index: HashMap<Stop, i32>,
}

impl<'a> Build<'a> {
    /// Starts a build of `model`: asks the model for the order, once.
    pub fn new(model: &'a ShellModel) -> Self {
        let mut index = HashMap::new();
        for (at, stop) in focus::order(model).into_iter().enumerate() {
            // The first place wins, as the position of a stop in the order.
            index
                .entry(stop)
                .or_insert_with(|| i32::try_from(at + 1).unwrap_or(i32::MAX));
        }
        Build { model, index }
    }

    /// The model this build draws.
    pub fn model(&self) -> &'a ShellModel {
        self.model
    }

    /// The Tab index a view gives `stop`: its place in `focus::order`, counted
    /// from 1. Rune visits a positive index before document order, so the
    /// model's order decides, not where the rail and the header sit in the
    /// tree; a stop not in the order gets 0 (document order).
    pub fn tab_index(&self, stop: &Stop) -> i32 {
        self.index.get(stop).copied().unwrap_or(0)
    }
}

impl Deref for Build<'_> {
    type Target = ShellModel;

    fn deref(&self) -> &ShellModel {
        self.model
    }
}
