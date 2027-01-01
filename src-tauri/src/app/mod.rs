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
    use tauri::utils::config::DisabledCspModificationKind;

    /// Compares the whole policy, so any change to it also has to be made here.
    #[test]
    fn content_security_policy_is_unchanged() {
        let context = context();
        let security = &context.config().app.security;

        assert_eq!(
            security.csp.as_ref().map(ToString::to_string).as_deref(),
            Some(concat!(
                "default-src 'none'; ",
                "script-src 'self'; ",
                "style-src 'self'; ",
                "img-src 'self'; ",
                "font-src 'self'; ",
                "connect-src ipc: http://ipc.localhost; ",
                "base-uri 'none'; ",
                "form-action 'none'; ",
                "object-src 'none'",
            )),
        );
        assert!(security.dev_csp.is_none(), "devCsp replaces csp in dev");
        assert!(
            matches!(
                security.dangerous_disable_asset_csp_modification,
                DisabledCspModificationKind::Flag(false)
            ),
            "Tauri must be able to add its script hashes to the policy"
        );
    }
}
