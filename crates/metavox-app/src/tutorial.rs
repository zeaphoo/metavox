//! Tutorial system — MC `Tutorial` + `TutorialSteps`.
//!
//! Five-step sequence shown to new players: MOVE, LOOK, FIND_TREE,
//! PUNCH_TREE, OPEN_INVENTORY. Each step shows a `TutorialToast` while its
//! `toast_timer` runs; steps advance on player action or timeout.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TutorialStep {
    Move,
    Look,
    FindTree,
    PunchTree,
    OpenInventory,
    Done,
}

/// Ticks a step waits for its trigger before timing out to the next step.
const STEP_TIMEOUT: u32 = 200;
/// Ticks the step's toast stays visible (MC TutorialSteps toastTimer).
const TOAST_TICKS: u32 = 100;

pub struct Tutorial {
    step: TutorialStep,
    step_timer: u32,
    toast_timer: u32,
    block_broken: bool,
    inventory_opened: bool,
}

impl Tutorial {
    pub fn new() -> Self {
        Self {
            step: TutorialStep::Move,
            step_timer: 0,
            toast_timer: TOAST_TICKS,
            block_broken: false,
            inventory_opened: false,
        }
    }

    #[allow(dead_code)]
    pub fn step(&self) -> TutorialStep {
        self.step
    }

    pub fn is_done(&self) -> bool {
        self.step == TutorialStep::Done
    }

    /// MC `Tutorial.onDestroyBlock`.
    pub fn on_block_broken(&mut self) {
        self.block_broken = true;
    }

    /// MC `Tutorial.onOpenInventory`.
    pub fn on_inventory_opened(&mut self) {
        self.inventory_opened = true;
    }

    /// MC `Tutorial.tick()`: advance the step machine.
    /// Returns the step's toast (title, description) while it should show.
    pub fn on_tick(&mut self, moved: bool, looked: bool) -> Option<(&'static str, &'static str)> {
        if self.step == TutorialStep::Done {
            return None;
        }

        self.step_timer += 1;
        let advance = match self.step {
            TutorialStep::Move => moved || self.step_timer >= STEP_TIMEOUT,
            TutorialStep::Look => looked || self.step_timer >= STEP_TIMEOUT,
            TutorialStep::FindTree => self.step_timer >= STEP_TIMEOUT,
            TutorialStep::PunchTree => self.block_broken || self.step_timer >= STEP_TIMEOUT,
            TutorialStep::OpenInventory => {
                self.inventory_opened || self.step_timer >= STEP_TIMEOUT
            }
            TutorialStep::Done => false,
        };
        self.block_broken = false;
        self.inventory_opened = false;

        if advance {
            self.advance();
        }

        if self.toast_timer > 0 {
            self.toast_timer -= 1;
            let (title, desc) = step_text(self.step);
            Some((title, desc))
        } else {
            None
        }
    }

    fn advance(&mut self) {
        self.step = match self.step {
            TutorialStep::Move => TutorialStep::Look,
            TutorialStep::Look => TutorialStep::FindTree,
            TutorialStep::FindTree => TutorialStep::PunchTree,
            TutorialStep::PunchTree => TutorialStep::OpenInventory,
            TutorialStep::OpenInventory => TutorialStep::Done,
            TutorialStep::Done => TutorialStep::Done,
        };
        self.step_timer = 0;
        if self.step != TutorialStep::Done {
            self.toast_timer = TOAST_TICKS;
        }
    }
}

impl Default for Tutorial {
    fn default() -> Self {
        Self::new()
    }
}

/// MC lang keys `tutorial.<step>.title/description`.
pub fn step_text(step: TutorialStep) -> (&'static str, &'static str) {
    match step {
        TutorialStep::Move => ("Move with W, A, S and D", "Jump with Space"),
        TutorialStep::Look => ("Look around", "Turn your mouse"),
        TutorialStep::FindTree => ("Find a tree", "Look at one"),
        TutorialStep::PunchTree => ("Destroy the tree", "Hold down the left mouse button"),
        TutorialStep::OpenInventory => ("Open your inventory", "Press E"),
        TutorialStep::Done => ("", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_advances_on_movement() {
        let mut t = Tutorial::new();
        // First tick shows the MOVE toast.
        let toast = t.on_tick(false, false);
        assert!(toast.is_some());
        assert_eq!(t.step(), TutorialStep::Move);
        t.on_tick(true, false);
        assert_eq!(t.step(), TutorialStep::Look);
    }

    #[test]
    fn full_sequence_via_actions() {
        let mut t = Tutorial::new();
        t.on_tick(true, false); // MOVE -> LOOK
        assert_eq!(t.step(), TutorialStep::Look);
        t.on_tick(false, true); // LOOK -> FIND_TREE
        assert_eq!(t.step(), TutorialStep::FindTree);
        for _ in 0..STEP_TIMEOUT {
            t.on_tick(false, false);
        }
        assert_eq!(t.step(), TutorialStep::PunchTree);
        t.on_block_broken();
        t.on_tick(false, false);
        assert_eq!(t.step(), TutorialStep::OpenInventory);
        t.on_inventory_opened();
        t.on_tick(false, false);
        assert!(t.is_done());
        assert_eq!(t.on_tick(false, false), None);
    }

    #[test]
    fn timeouts_advance_all_steps() {
        let mut t = Tutorial::new();
        for _ in 0..STEP_TIMEOUT * 5 + 5 {
            t.on_tick(false, false);
        }
        assert!(t.is_done());
    }

    #[test]
    fn toast_shows_for_toast_ticks() {
        let mut t = Tutorial::new();
        let mut shown = 0;
        for _ in 0..TOAST_TICKS + 10 {
            if t.on_tick(false, false).is_some() {
                shown += 1;
            }
            if t.step() != TutorialStep::Move {
                break;
            }
        }
        assert_eq!(shown, TOAST_TICKS as i32);
    }
}
