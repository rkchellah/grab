//! Window, navigation and start-up.

/// Opens the main window and returns when the app closes.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default().run(context())
}

fn context() -> tauri::Context {
    tauri::generate_context!()
}

#[cfg(test)]
mod tests {
    use super::context;

    #[test]
    fn content_security_policy_is_strict() {
        let context = context();
        let policy = context
            .config()
            .app
            .security
            .csp
            .as_ref()
            .expect("tauri.conf.json must set a content security policy")
            .to_string();

        assert!(policy.contains("default-src 'none'"), "{policy}");
        assert!(policy.contains("script-src 'self';"), "{policy}");
        assert!(!policy.contains("unsafe"), "{policy}");
        assert!(!policy.contains('*'), "{policy}");
    }
}
