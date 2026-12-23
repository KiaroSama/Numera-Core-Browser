//! Update panel row state and re-exports for launcher IPC actions.

use core_updater::UpdateComponent;

pub use crate::actions::{CoreClientActions, LauncherActions};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentUpdateRow {
    pub component: UpdateComponent,
    pub installed_version: String,
    pub available_version: Option<String>,
    pub auto_stable_enabled: bool,
    pub status_message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePanelState {
    pub components: Vec<ComponentUpdateRow>,
}

impl UpdatePanelState {
    pub fn default_rows() -> Self {
        Self {
            components: [
                UpdateComponent::Core,
                UpdateComponent::Chromium,
                UpdateComponent::Firefox,
            ]
            .into_iter()
            .map(|component| ComponentUpdateRow {
                component,
                installed_version: if component == UpdateComponent::Core {
                    crate::state::CORE_VERSION.to_owned()
                } else {
                    String::new()
                },
                available_version: None,
                auto_stable_enabled: true,
                status_message: String::new(),
            })
            .collect(),
        }
    }

    pub fn toggle_auto_stable(&mut self, component: UpdateComponent) {
        if let Some(row) = self
            .components
            .iter_mut()
            .find(|row| row.component == component)
        {
            row.auto_stable_enabled = !row.auto_stable_enabled;
        }
    }

    pub fn set_status(&mut self, component: UpdateComponent, msg: impl Into<String>) {
        if let Some(row) = self
            .components
            .iter_mut()
            .find(|row| row.component == component)
        {
            row.status_message = msg.into();
        }
    }
}
