#![forbid(unsafe_code)]

use identity::{AccessControl, Permission, RoleType, Scope, SqliteIdentityStore, TenantId};
use std::process::Command;
use tempfile::tempdir;

#[test]
fn test_bootstrap_operator() {
    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("fusionpanel.db");

    let output = Command::new(env!("CARGO_BIN_EXE_fusionpanel-cli"))
        .args([
            "--json",
            "bootstrap",
            "operator",
            "--database-url",
            db_path.to_str().unwrap(),
            "--username",
            "testadmin",
            "--password",
            "test-only-password",
        ])
        .output()
        .expect("Failed to execute command");
    assert!(output.status.success());
    let bootstrap: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let tenant_id: TenantId = bootstrap["tenant_id"].as_str().unwrap().parse().unwrap();

    let store = SqliteIdentityStore::open(&db_path).unwrap();
    let user = store.get_user_by_username("testadmin").unwrap().unwrap();
    let bindings = store.get_user_role_bindings(user.id()).unwrap();
    assert!(bindings
        .iter()
        .any(|b| b.role.role_type == RoleType::SuperAdmin && b.scope == Scope::Global));
    let tenant_binding = bindings
        .iter()
        .find(|b| b.scope == Scope::Tenant { tenant_id })
        .unwrap();
    assert_eq!(tenant_binding.role.role_type, RoleType::TenantAdmin);

    // The tenant-scoped grant cannot authorize a different tenant.
    let other = Scope::Tenant {
        tenant_id: TenantId::new_v4(),
    };
    assert!(AccessControl::evaluate_principal(
        user.id(),
        std::slice::from_ref(tenant_binding),
        Permission::SiteRead,
        &other,
    )
    .is_err());
}
