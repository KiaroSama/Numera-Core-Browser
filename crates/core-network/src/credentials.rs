use std::{collections::BTreeMap, fmt, sync::Mutex};

use base64::{Engine, engine::general_purpose::STANDARD};
use core_contracts::CoreError;
use core_domain::{ErrorCode, SecretRef, SessionId};
use zeroize::Zeroizing;

use crate::core_error;

pub struct ProtectedCredential {
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl ProtectedCredential {
    pub fn new(
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, CoreError> {
        let username = Zeroizing::new(username.into());
        let password = Zeroizing::new(password.into());
        if !valid_credential(&username) || !valid_credential(&password) || username.contains(':') {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "Invalid proxy credential format.",
            ));
        }
        Ok(Self { username, password })
    }

    pub fn username(&self) -> &str {
        self.username.as_str()
    }

    pub fn password(&self) -> &str {
        self.password.as_str()
    }

    pub fn basic_auth_header(&self) -> Zeroizing<String> {
        let mut plain = Zeroizing::new(String::with_capacity(
            self.username.len() + self.password.len() + 1,
        ));
        plain.push_str(&self.username);
        plain.push(':');
        plain.push_str(&self.password);
        let mut header = Zeroizing::new(String::with_capacity(6 + plain.len().div_ceil(3) * 4));
        header.push_str("Basic ");
        STANDARD.encode_string(plain.as_bytes(), &mut header);
        header
    }
}

fn valid_credential(value: &str) -> bool {
    (1..=255).contains(&value.len()) && !value.contains(['\r', '\n', '\0'])
}

impl fmt::Debug for ProtectedCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProtectedCredential")
            .field("username", &"[REDACTED]")
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialLease {
    pub secret_ref: SecretRef,
    pub principal: String,
    pub session_id: SessionId,
}

pub trait CredentialStore: Send + Sync {
    fn resolve(
        &self,
        principal: &str,
        session_id: &SessionId,
        secret_ref: &SecretRef,
    ) -> Result<ProtectedCredential, CoreError>;
}

#[derive(Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<BTreeMap<SecretRef, (CredentialLease, ProtectedCredential)>>,
}

impl MemoryCredentialStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(
        &self,
        lease: CredentialLease,
        credential: ProtectedCredential,
    ) -> Result<(), CoreError> {
        if lease.principal.trim().is_empty() {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "A credential lease requires a principal.",
            ));
        }
        let mut entries = self.entries.lock().map_err(|_| store_unavailable())?;
        if entries
            .get(&lease.secret_ref)
            .is_some_and(|(existing, _)| existing != &lease)
        {
            return Err(access_denied());
        }
        entries.insert(lease.secret_ref.clone(), (lease, credential));
        Ok(())
    }

    pub fn revoke_session(&self, session_id: &SessionId) {
        match self.entries.lock() {
            Ok(mut entries) => entries.retain(|_, (lease, _)| &lease.session_id != session_id),
            Err(poisoned) => poisoned.into_inner().clear(),
        }
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn resolve(
        &self,
        principal: &str,
        session_id: &SessionId,
        secret_ref: &SecretRef,
    ) -> Result<ProtectedCredential, CoreError> {
        let entries = self.entries.lock().map_err(|_| store_unavailable())?;
        let (lease, credential) = entries.get(secret_ref).ok_or_else(|| {
            core_error(
                ErrorCode::AuthenticationFailed,
                "Proxy credential is unavailable.",
            )
        })?;
        if lease.principal != principal || &lease.session_id != session_id {
            return Err(access_denied());
        }
        Ok(ProtectedCredential {
            username: credential.username.clone(),
            password: credential.password.clone(),
        })
    }
}

impl fmt::Debug for MemoryCredentialStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let entries = self.entries.lock().map_or_else(
            |poisoned| poisoned.into_inner().len(),
            |entries| entries.len(),
        );
        f.debug_struct("MemoryCredentialStore")
            .field("entries", &entries)
            .field("values", &"[REDACTED]")
            .finish()
    }
}

fn store_unavailable() -> CoreError {
    core_error(
        ErrorCode::AuthenticationFailed,
        "Proxy credential store is unavailable.",
    )
}

fn access_denied() -> CoreError {
    core_error(
        ErrorCode::AuthorizationDenied,
        "Proxy credential is not leased to this principal and session.",
    )
}
