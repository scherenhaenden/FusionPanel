//! Common identity operations shared by SQLite and explicitly activated PostgreSQL.
#![forbid(unsafe_code)]

use crate::{
    IdentityError, PostgresIdentityStore, RoleBinding, Session, SessionId, SqliteIdentityStore,
    TenantId, User, UserId,
};
use chrono::{DateTime, Utc};

type Result<T> = std::result::Result<T, IdentityError>;

// Keep the contract and both implementations in lockstep. Each operation is
// synchronous. The PostgreSQL implementation yields Tokio workers during I/O.
macro_rules! identity_operations {
    ($(fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $result:ty;)+) => {
        /// Persistence operations used by API authentication and administration.
        pub trait IdentityBackend: Send {
            $(fn $name(&self, $($arg: $ty),*) -> Result<$result>;)+
        }
        impl IdentityBackend for SqliteIdentityStore {
            $(fn $name(&self, $($arg: $ty),*) -> Result<$result> {
                SqliteIdentityStore::$name(self, $($arg),*)
            })+
        }
        impl IdentityBackend for PostgresIdentityStore {
            $(fn $name(&self, $($arg: $ty),*) -> Result<$result> {
                PostgresIdentityStore::$name(self, $($arg),*)
            })+
        }
    };
}

identity_operations! {
    fn create_user(user: &User) -> ();
    fn get_user(id: UserId) -> Option<User>;
    fn get_user_by_username(name: &str) -> Option<User>;
    fn save_session(session: &Session) -> ();
    fn get_session(id: SessionId) -> Option<Session>;
    fn authenticate_session(id: SessionId, now: DateTime<Utc>) -> Session;
    fn update_session_touch(id: SessionId, now: DateTime<Utc>) -> ();
    fn revoke_session(id: SessionId, reason: &str) -> ();
    fn list_tenant_sessions(tenant: TenantId) -> Vec<Session>;
    fn save_role_binding(binding: &RoleBinding) -> ();
    fn get_user_role_bindings(user: UserId) -> Vec<RoleBinding>;
    fn record_revocation(kind: &str, target: &str, reason: &str) -> ();
    fn is_revoked(session: &Session) -> bool;
    fn list_users_for_tenant(tenant: TenantId) -> Vec<User>;
    fn delete_user_for_tenant(tenant: TenantId, user: UserId) -> bool;
}
