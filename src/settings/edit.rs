use crate::secrets::{ApiKey, SecretError, SecretStore};

use super::{Settings, SettingsError, SettingsStore, storage};

pub enum KeyEdit {
    Replace { provider: String, key: ApiKey },
    Remove { provider: String },
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("配置已在另一窗口或进程中修改，请核对后重试")]
    Conflict,
    #[error("已存在同名的显示名称")]
    DuplicateMappingName,
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    Secrets(#[from] SecretError),
    #[error("保存配置失败，恢复先前的 API Key 也未成功")]
    KeyRollback,
}

impl SettingsStore {
    pub fn edit_current(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<(), EditError>,
    ) -> Result<Settings, EditError> {
        let _lock = storage::exclusive_lock(&self.directory.join("settings.lock"))
            .map_err(SettingsError::from)?;
        let mut settings = self.load()?.settings;
        change(&mut settings)?;
        settings.repair_selection();
        self.save_locked(&settings)?;
        Ok(settings)
    }

    pub fn edit(
        &self,
        expected: &Settings,
        mut next: Settings,
        key: Option<KeyEdit>,
    ) -> Result<Settings, EditError> {
        let _lock = storage::exclusive_lock(&self.directory.join("settings.lock"))
            .map_err(SettingsError::from)?;
        if self.load()?.settings != *expected {
            return Err(EditError::Conflict);
        }
        next.repair_selection();
        next.validate()?;
        if let Some(key) = key {
            let secrets = SecretStore::new(&self.directory);
            let (id, new) = match key {
                KeyEdit::Replace { provider, key } => (provider, Some(key)),
                KeyEdit::Remove { provider } => (provider, None),
            };
            if new.is_some() && !next.providers.iter().any(|provider| provider.id == id) {
                return Err(SecretError::InvalidProvider.into());
            }
            let _vault_lock = secrets.lock()?;
            let previous = secrets.replace_locked(&id, new)?;
            if let Err(error) = self.save_locked(&next) {
                secrets
                    .replace_locked(&id, previous)
                    .map_err(|_| EditError::KeyRollback)?;
                return Err(error.into());
            }
        } else {
            self.save_locked(&next)?;
        }
        Ok(next)
    }
}
