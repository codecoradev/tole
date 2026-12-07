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
//! The moment (`ShellModel::moment_view`) and the notice that follows from it
//! are made once too: the order, the page, the card and the notice all read the
//! same value, so they cannot disagree about whether a button is drawn.
//!
//! A `Build` derefs to the [`ShellModel`] it was made from, so a view reads
//! `b.state`, `b.filter` and so on as before.

use std::collections::HashMap;
use std::ops::Deref;

use tole_desktop_model::MomentView;

use crate::focus::{self, Stop};
use crate::model::ShellModel;
use crate::moment::press_of;
use crate::notice::Notice;

/// The model and the Tab index of every stop, made once per view build.
#[derive(Debug)]
pub struct Build<'a> {
    model: &'a ShellModel,
    index: HashMap<Stop, i32>,
    moment: Option<MomentView>,
    notice: Option<Notice>,
}

impl<'a> Build<'a> {
    /// Starts a build of `model`: asks the model for the order, once.
    pub fn new(model: &'a ShellModel) -> Self {
        let moment = model.moment_view();
        let notice = model.notice_with(moment.as_ref());
        let mut index = HashMap::new();
        let order = focus::order_with(model, moment.as_ref(), notice.as_ref());
        for (at, stop) in order.into_iter().enumerate() {
            // The first place wins, as the position of a stop in the order.
            index
                .entry(stop)
                .or_insert_with(|| i32::try_from(at + 1).unwrap_or(i32::MAX));
        }
        Build {
            model,
            index,
            moment,
            notice,
        }
    }

    /// The moment this build draws, if there is one (a page or a card).
    pub fn moment(&self) -> Option<&MomentView> {
        self.moment.as_ref()
    }

    /// The notice this build draws, with the button it keeps: none when the
    /// moment draws the same one.
    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// The button the moment draws: the action and its label.
    pub fn moment_press(&self) -> Option<(tole_desktop_model::OwnerAction, &'static str)> {
        press_of(self.moment.as_ref(), self.model.actionable)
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
