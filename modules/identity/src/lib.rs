#![forbid(unsafe_code)]

//! Identity and permissions module for FusionPanel (S08).

pub mod backend;
pub mod capabilities;
pub mod error;
pub mod password;
pub mod postgres;
pub mod rbac;
pub mod session;
pub mod storage;
pub mod types;

pub use backend::IdentityBackend;
pub use capabilities::{get_owned_capabilities, CapabilityInfo, CapabilityStatus};
pub use error::IdentityError;
pub use password::PasswordManager;
pub use postgres::PostgresIdentityStore;
pub use rbac::{AccessControl, Permission, Role, RoleBinding, RoleType, Scope};
pub use session::{RevocationManager, Session, MAX_IDLE_TIMEOUT_SECONDS, MAX_SESSION_TTL_SECONDS};
pub use storage::SqliteIdentityStore;
pub use types::{
    AppliedResult, ObservedState, Plan, RoleId, SessionId, SiteId, TenantId, User, UserId,
    UserStatus,
};
