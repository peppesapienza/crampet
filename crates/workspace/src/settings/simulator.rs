use std::sync::Arc;

use async_trait::async_trait;
use crampet_primitives::CrampetError;

use crate::step::Step;

/// "Keep the simulator ready between runs" (ADR-0019): Engine's methods of the same names.
#[async_trait]
pub trait SimulatorSetting: Send + Sync + std::fmt::Debug {
    async fn keeps_simulator_ready(&self) -> Result<bool, CrampetError>;
    async fn set_keeps_simulator_ready(&self, keeps: bool) -> Result<(), CrampetError>;
}

/// The setting as the Settings window shows it.
#[derive(Debug)]
pub struct SimulatorSettingModel {
    pub keeps_ready: bool,
    /// Why the setting couldn't be read or changed.
    pub failure: Option<CrampetError>,
    setting: Arc<dyn SimulatorSetting>,
    /// As last read or written; `None` until then.
    saved: Option<bool>,
    is_saving: bool,
}

impl SimulatorSettingModel {
    pub fn new(setting: Arc<dyn SimulatorSetting>) -> Self {
        Self {
            // The default, until it's read.
            keeps_ready: true,
            failure: None,
            setting,
            saved: None,
            is_saving: false,
        }
    }

    pub fn begin_load(&mut self) -> Step<Self> {
        let setting = Arc::clone(&self.setting);
        Step::then(
            async move { setting.keeps_simulator_ready().await },
            |model: &mut Self, read| match read {
                // A choice made meanwhile stands.
                _ if model.is_saving || model.saved.is_some() => {}
                Ok(keeps) => {
                    model.keeps_ready = keeps;
                    model.saved = Some(keeps);
                }
                // As the runs do without the setting.
                Err(error) => {
                    model.keeps_ready = false;
                    model.failure = Some(error);
                }
            },
        )
    }

    /// Shows the choice at once, and goes back to what was saved if this one can't be.
    pub fn begin_set(&mut self, keeps: bool) -> Step<Self> {
        self.keeps_ready = keeps;
        self.failure = None;
        self.save()
    }

    /// One at a time, so that the last choice is the one that stays.
    fn save(&mut self) -> Step<Self> {
        let keeps = self.keeps_ready;
        if self.is_saving || self.saved == Some(keeps) {
            return Step::Done;
        }
        self.is_saving = true;
        let setting = Arc::clone(&self.setting);
        Step::wait(
            async move { setting.set_keeps_simulator_ready(keeps).await },
            move |model: &mut Self, written| {
                model.is_saving = false;
                if let Err(error) = written {
                    model.keeps_ready = model.saved.unwrap_or(!keeps);
                    model.failure = Some(error);
                    return Step::Done;
                }
                model.saved = Some(keeps);
                model.save()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crampet_primitives::error::Code;

    use super::*;

    #[derive(Debug, Default)]
    struct Saved {
        keeps: Mutex<bool>,
        refuses: bool,
    }

    #[async_trait]
    impl SimulatorSetting for Saved {
        async fn keeps_simulator_ready(&self) -> Result<bool, CrampetError> {
            Ok(*self.keeps.lock().unwrap())
        }

        async fn set_keeps_simulator_ready(&self, keeps: bool) -> Result<(), CrampetError> {
            if self.refuses {
                return Err(CrampetError::new(Code::StorageFailed, "Can't write"));
            }
            *self.keeps.lock().unwrap() = keeps;
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_choice_is_saved_and_read_back() {
        // Given a setting that's off
        let saved = Arc::new(Saved::default());
        let mut model = SimulatorSettingModel::new(saved.clone());

        // When it's turned on
        model.begin_set(true).run(&mut model).await;

        // Then it's saved, and a new model reads it
        assert!(*saved.keeps.lock().unwrap());

        let mut reopened = SimulatorSettingModel::new(saved);
        reopened.begin_load().run(&mut reopened).await;
        assert!(reopened.keeps_ready);
    }

    #[tokio::test]
    async fn a_choice_that_cant_be_saved_is_undone() {
        // Given a setting that refuses writes
        let mut model = SimulatorSettingModel::new(Arc::new(Saved {
            refuses: true,
            ..Saved::default()
        }));
        model.begin_load().run(&mut model).await;

        // When it's turned on
        let step = model.begin_set(true);

        // Then it shows at once, then goes back and says why
        assert!(model.keeps_ready, "shown at once");
        step.run(&mut model).await;
        assert!(!model.keeps_ready);
        assert_eq!(model.failure.unwrap().message, "Can't write");
    }

    #[tokio::test]
    async fn the_last_of_quick_choices_is_saved() {
        // Given a first choice still saving
        let saved = Arc::new(Saved::default());
        let mut model = SimulatorSettingModel::new(saved.clone());

        // When a second is made before it lands
        let first = model.begin_set(true);
        assert!(model.begin_set(false).is_done(), "waits for the first");
        first.run(&mut model).await;

        // Then the second is what's saved
        assert!(!*saved.keeps.lock().unwrap());
        assert!(!model.keeps_ready);
    }

    #[tokio::test]
    async fn reading_late_doesnt_undo_a_choice() {
        // Given a read still pending
        let mut model = SimulatorSettingModel::new(Arc::new(Saved::default()));
        let load = model.begin_load();

        // When a choice is made before it answers
        let _ = model.begin_set(true);
        load.run(&mut model).await;

        // Then the choice stands
        assert!(model.keeps_ready);
    }
}
