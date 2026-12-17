#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    #[test]
    fn e2e_admin_crate_compiles_with_forbid_unsafe() {
        let crate_name = env!("CARGO_PKG_NAME");
        assert_eq!(crate_name, "e2e-admin");
    }
}
