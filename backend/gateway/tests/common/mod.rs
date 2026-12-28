//! Shared safety check for integration tests that can truncate tables.
use qingci_gateway::config::normalize_database_url;
use sqlx::mysql::MySqlConnectOptions;

pub fn is_test_database(url: &str) -> bool {
    // Use the driver's decoded database name, never the host, credentials or query string.
    url.starts_with("mysql://")
        && url.parse::<MySqlConnectOptions>().is_ok_and(|options| {
            options
                .get_database()
                .is_some_and(|name| name.ends_with("_test") && !name.contains(['/', '\\', '\0']))
        })
}

pub fn database_url() -> Option<String> {
    let raw = match std::env::var("TEST_DATABASE_URL") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return None,
        Err(_) => panic!("TEST_DATABASE_URL is not valid UTF-8"),
    };
    let url = normalize_database_url(&raw);
    assert!(
        is_test_database(&url),
        "TEST_DATABASE_URL must point to a disposable MySQL database ending in _test"
    );
    Some(url)
}
