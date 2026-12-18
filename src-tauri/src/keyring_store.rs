use ibr_proxy_shared::models::ProfileSecret;
use keyring::{Entry, Error as KeyringError};

const SERVICE_NAME: &str = "su.increase.ibr-proxy";

fn account_key(profile_id: &str) -> String {
    format!("profile:{profile_id}")
}

pub fn save_secret(profile_id: &str, secret: &ProfileSecret) -> Result<(), String> {
    let entry = Entry::new(SERVICE_NAME, &account_key(profile_id))
        .map_err(|e| format!("Ошибка доступа к системному хранилищу ключей: {e}"))?;

    if secret.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => return Ok(()),
            Err(e) => return Err(format!("Не удалось очистить секрет в хранилище ОС: {e}")),
        }
    }

    let payload = serde_json::to_string(secret)
        .map_err(|e| format!("Ошибка сериализации секрета: {e}"))?;
    entry
        .set_password(&payload)
        .map_err(|e| format!("Не удалось сохранить секрет в системном хранилище ОС: {e}"))
}

pub fn get_secret(profile_id: &str) -> Result<Option<ProfileSecret>, String> {
    let entry = Entry::new(SERVICE_NAME, &account_key(profile_id))
        .map_err(|e| format!("Ошибка доступа к системному хранилищу ключей: {e}"))?;

    match entry.get_password() {
        Ok(raw) => {
            let parsed = serde_json::from_str::<ProfileSecret>(&raw)
                .map_err(|e| format!("Ошибка чтения секрета из хранилища ОС: {e}"))?;
            Ok(Some(parsed))
        }
        Err(KeyringError::NoEntry) => Ok(None),
        Err(e) => Err(format!("Не удалось прочитать секрет из хранилища ОС: {e}")),
    }
}

pub fn delete_secret(profile_id: &str) -> Result<(), String> {
    let entry = Entry::new(SERVICE_NAME, &account_key(profile_id))
        .map_err(|e| format!("Ошибка доступа к системному хранилищу ключей: {e}"))?;

    match entry.delete_credential() {
        Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
        Err(e) => Err(format!("Не удалось удалить секрет из хранилища ОС: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_keyring_roundtrip() {
        let test_id = "stage1-unit-test-ephemeral";
        let secret = ProfileSecret {
            password: Some("SuperSecret_123!".into()),
            uuid: Some("550e8400-e29b-41d4-a716-446655440000".into()),
            private_key: None,
        };

        save_secret(test_id, &secret).expect("save_secret into OS keyring failed");
        let loaded = get_secret(test_id)
            .expect("get_secret from OS keyring failed")
            .expect("saved secret not found in OS keyring");
        assert_eq!(loaded, secret);

        delete_secret(test_id).expect("delete_secret from OS keyring failed");
        let after = get_secret(test_id).expect("get_secret after delete failed");
        assert!(after.is_none());
    }
}
