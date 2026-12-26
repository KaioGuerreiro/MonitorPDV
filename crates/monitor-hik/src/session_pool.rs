use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::isapi::parse_ezviz_verification_code;
use crate::sdk::{HikSdk, NetDvrDeviceInfoV30};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DvrKey {
    pub ip: String,
    pub port: u16,
    pub user: String,
    pub pass: String,
}

#[derive(Clone)]
pub struct DvrSessionInfo {
    pub _key: DvrKey,
    pub user_id: i32,
    pub dev_info: NetDvrDeviceInfoV30,
    pub ezviz_secret: String,
}

struct PoolEntry {
    info: DvrSessionInfo,
    refs: usize,
}

/// Shares a single `NET_DVR_Login_V40` handle per `(ip, port, user, pass)` across all active streams.
pub struct SessionPool {
    sdk: Arc<HikSdk>,
    sessions: Mutex<HashMap<DvrKey, PoolEntry>>,
}

impl SessionPool {
    pub fn new(sdk: Arc<HikSdk>) -> Self {
        Self {
            sdk,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn acquire(&self, key: DvrKey) -> Result<DvrSessionInfo, (u32, String)> {
        {
            let mut map = self.sessions.lock();
            if let Some(entry) = map.get_mut(&key) {
                entry.refs += 1;
                return Ok(entry.info.clone());
            }
        }

        let (user_id, dev_info) = self
            .sdk
            .login_v40(&key.ip, key.port, &key.user, &key.pass)
            .map_err(|code| {
                (
                    code,
                    format!(
                        "Falha ao conectar em {}:{} — {} (código {code})",
                        key.ip,
                        key.port,
                        crate::sdk::translate_error(code)
                    ),
                )
            })?;

        let ezviz_secret = self
            .sdk
            .isapi_get(user_id, "/ISAPI/System/Network/EZVIZ", 32768)
            .map(|xml| parse_ezviz_verification_code(&xml))
            .unwrap_or_default();

        let info = DvrSessionInfo {
            _key: key.clone(),
            user_id,
            dev_info,
            ezviz_secret,
        };

        let mut map = self.sessions.lock();
        if let Some(existing) = map.get_mut(&key) {
            // Another thread logged in simultaneously; release our duplicate login.
            self.sdk.logout(user_id);
            existing.refs += 1;
            return Ok(existing.info.clone());
        }
        map.insert(
            key,
            PoolEntry {
                info: info.clone(),
                refs: 1,
            },
        );
        Ok(info)
    }

    pub fn release(&self, key: &DvrKey) {
        let logout_id = {
            let mut map = self.sessions.lock();
            if let Some(entry) = map.get_mut(key) {
                entry.refs = entry.refs.saturating_sub(1);
                if entry.refs == 0 {
                    let removed = map.remove(key).unwrap();
                    Some(removed.info.user_id)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(uid) = logout_id {
            self.sdk.logout(uid);
        }
    }

    pub fn invalidate(&self, key: &DvrKey, user_id: i32) {
        let should_logout = {
            let mut map = self.sessions.lock();
            if let Some(entry) = map.get(key) {
                if entry.info.user_id == user_id {
                    map.remove(key);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if should_logout {
            self.sdk.logout(user_id);
        }
    }

    pub fn shutdown(&self) {
        let entries: Vec<i32> = {
            let mut map = self.sessions.lock();
            map.drain().map(|(_, e)| e.info.user_id).collect()
        };
        for uid in entries {
            self.sdk.logout(uid);
        }
    }
}
