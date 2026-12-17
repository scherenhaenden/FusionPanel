#![forbid(unsafe_code)]

/// Multi-DB and container E2E test module.
/// This module provides structures and helpers for executing
/// E2E tests against PostgreSQL and MariaDB/MySQL using Docker Compose.
pub struct E2eData;

#[cfg(test)]
mod tests {
    use super::E2eData;

    #[test]
    fn e2e_data_marker_is_constructible() {
        let _ = E2eData;
    }
}
