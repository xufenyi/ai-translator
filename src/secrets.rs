use std::{collections::BTreeMap, fs, io, path::PathBuf};

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use thiserror::Error;
use zeroize::Zeroizing;

use crate::{settings::valid_id, storage};

pub const API_KEY_FILE: &str = "apikey.enc";
const LOCAL_KEY_FILE: &str = "apikey.key";
const MAGIC: &[u8] = b"AITKEY\x01";
const NONCE_SIZE: usize = 24;

pub struct ApiKey(Zeroizing<String>);

impl ApiKey {
    pub fn new(value: String) -> Result<Self, SecretError> {
        let mut value = Zeroizing::new(value);
        if value.trim() != value.as_str() {
            value = Zeroizing::new(value.trim().to_owned());
        }
        if value.is_empty() || !value.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
            return Err(SecretError::InvalidApiKey);
        }
        Ok(Self(value))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("API Key 文件操作失败")]
    Io(#[from] io::Error),
    #[error("API Key 为空或包含无效字符")]
    InvalidApiKey,
    #[error("服务商 ID 无效")]
    InvalidProvider,
    #[error("API Key 加密文件或本地加密材料无效")]
    InvalidVault,
    #[error("无法生成加密所需的随机数")]
    Random,
}

pub struct SecretStore {
    directory: PathBuf,
}

type KeyMap = BTreeMap<String, ApiKey>;

impl SecretStore {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn get(&self, provider_id: &str) -> Result<Option<ApiKey>, SecretError> {
        if !valid_id(provider_id) {
            return Err(SecretError::InvalidProvider);
        }
        Ok(self.read_keys()?.remove(provider_id))
    }

    pub fn set(&self, provider_id: &str, key: ApiKey) -> Result<(), SecretError> {
        self.replace(provider_id, Some(key)).map(|_| ())
    }

    pub fn remove(&self, provider_id: &str) -> Result<bool, SecretError> {
        self.replace(provider_id, None).map(|key| key.is_some())
    }

    pub(crate) fn replace(
        &self,
        provider_id: &str,
        key: Option<ApiKey>,
    ) -> Result<Option<ApiKey>, SecretError> {
        let _lock = self.lock()?;
        self.replace_locked(provider_id, key)
    }

    pub(crate) fn lock(&self) -> Result<fs::File, SecretError> {
        Ok(storage::exclusive_lock(
            &self.directory.join("apikey.lock"),
        )?)
    }

    pub(crate) fn replace_locked(
        &self,
        provider_id: &str,
        key: Option<ApiKey>,
    ) -> Result<Option<ApiKey>, SecretError> {
        if !valid_id(provider_id) {
            return Err(SecretError::InvalidProvider);
        }
        let mut keys = self.read_keys()?;
        let previous = if let Some(key) = key {
            keys.insert(provider_id.into(), key)
        } else if let Some(previous) = keys.remove(provider_id) {
            Some(previous)
        } else {
            return Ok(None);
        };
        if keys.is_empty() {
            fs::remove_file(self.directory.join(API_KEY_FILE))?;
        } else {
            self.write_keys(&keys)?;
        }
        Ok(previous)
    }

    fn read_keys(&self) -> Result<KeyMap, SecretError> {
        let Some(file) = storage::optional_read(&self.directory.join(API_KEY_FILE))? else {
            return Ok(KeyMap::new());
        };
        let data = file.strip_prefix(MAGIC).ok_or(SecretError::InvalidVault)?;
        let (nonce, encrypted) = data
            .split_at_checked(NONCE_SIZE)
            .ok_or(SecretError::InvalidVault)?;
        let key = self.local_key(false)?;
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let encoded = Zeroizing::new(
            cipher
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        msg: encrypted,
                        aad: MAGIC,
                    },
                )
                .map_err(|_| SecretError::InvalidVault)?,
        );
        let values: BTreeMap<String, String> =
            serde_json::from_slice(&encoded).map_err(|_| SecretError::InvalidVault)?;
        values
            .into_iter()
            .map(|(id, key)| {
                let key = ApiKey::new(key).map_err(|_| SecretError::InvalidVault)?;
                if !valid_id(&id) {
                    return Err(SecretError::InvalidVault);
                }
                Ok((id, key))
            })
            .collect()
    }

    fn write_keys(&self, keys: &KeyMap) -> Result<(), SecretError> {
        let values: BTreeMap<&str, &str> = keys
            .iter()
            .map(|(id, key)| (id.as_str(), key.as_str()))
            .collect();
        let encoded = Zeroizing::new(serde_json::to_vec(&values).map_err(io::Error::other)?);
        let key = self.local_key(true)?;
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let mut nonce = [0; NONCE_SIZE];
        getrandom::fill(&mut nonce).map_err(|_| SecretError::Random)?;
        let encrypted = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &encoded,
                    aad: MAGIC,
                },
            )
            .map_err(|_| SecretError::InvalidVault)?;
        let mut contents = Vec::with_capacity(MAGIC.len() + NONCE_SIZE + encrypted.len());
        contents.extend_from_slice(MAGIC);
        contents.extend_from_slice(&nonce);
        contents.extend_from_slice(&encrypted);
        storage::write_atomic(&self.directory.join(API_KEY_FILE), &contents)?;
        Ok(())
    }

    fn local_key(&self, create: bool) -> Result<Zeroizing<[u8; 32]>, SecretError> {
        let path = self.directory.join(LOCAL_KEY_FILE);
        let mut key = Zeroizing::new([0; 32]);
        if let Some(bytes) = storage::optional_read(&path)? {
            let bytes = Zeroizing::new(bytes);
            if bytes.len() != key.len() {
                return Err(SecretError::InvalidVault);
            }
            key.copy_from_slice(&bytes);
        } else if create {
            getrandom::fill(&mut *key).map_err(|_| SecretError::Random)?;
            storage::staging_file(&path, &*key)?
                .persist_noclobber(&path)
                .map_err(|error| error.error)?;
        } else {
            return Err(SecretError::InvalidVault);
        }
        Ok(key)
    }
}
