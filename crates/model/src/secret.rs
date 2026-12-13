//! 系统钥匙串：API key 只进 keychain，不写配置、不进日志。

use crate::ModelError;

const SERVICE: &str = "EnvPilot";

fn entry(account: &str) -> Result<keyring::Entry, ModelError> {
    if account.trim().is_empty() {
        return Err(ModelError::InvalidConfig(
            "钥匙串 account 不能为空".to_string(),
        ));
    }
    keyring::Entry::new(SERVICE, account).map_err(keychain_error)
}

fn keychain_error(err: keyring::Error) -> ModelError {
    ModelError::Keychain(err.to_string())
}

/// 保存 key；空字符串等于删除。
pub fn save_api_key(account: &str, api_key: &str) -> Result<(), ModelError> {
    if api_key.trim().is_empty() {
        return delete_api_key(account);
    }
    entry(account)?
        .set_password(api_key)
        .map_err(keychain_error)
}

pub fn load_api_key(account: &str) -> Result<Option<String>, ModelError> {
    match entry(account)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(keychain_error(err)),
    }
}

/// 幂等：没有条目也算成功。
pub fn delete_api_key(account: &str) -> Result<(), ModelError> {
    match entry(account)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(keychain_error(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_account_is_rejected() {
        assert!(matches!(
            save_api_key("  ", "sk-x"),
            Err(ModelError::InvalidConfig(_))
        ));
    }
}
