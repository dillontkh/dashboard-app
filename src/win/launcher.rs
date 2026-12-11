use crate::config::{LauncherItem, LauncherKind};
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Validates a launcher item's target and arguments before execution.
pub fn validate_launcher_item(item: &LauncherItem) -> Result<(), String> {
    let target = item.target.trim();
    if target.is_empty() {
        return Err(format!("Launcher '{}' has an empty target", item.label));
    }
    if target.contains('\0') {
        return Err(format!("Launcher '{}' target contains NUL byte", item.label));
    }
    if let Some(args) = &item.args {
        if args.contains('\0') {
            return Err(format!("Launcher '{}' args contain NUL byte", item.label));
        }
    }

    if item.kind == LauncherKind::Url {
        if target.chars().any(char::is_whitespace) {
            return Err(format!("URL launcher '{}' contains whitespace", item.label));
        }
        let lower = target.to_ascii_lowercase();
        let has_valid_scheme = lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ms-");
        if !has_valid_scheme {
            return Err(format!(
                "URL launcher '{}' must start with http://, https://, or ms-",
                item.label
            ));
        }
    }

    Ok(())
}

fn shell_execute_open(target: &str, args: Option<&str>) -> Result<(), String> {
    let wide_target = HSTRING::from(target);
    let wide_args = args.map(HSTRING::from);
    let params_pcwstr = wide_args
        .as_ref()
        .map(|s| PCWSTR::from_raw(s.as_ptr()))
        .unwrap_or_else(PCWSTR::null);

    let instance = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR::from_raw(wide_target.as_ptr()),
            params_pcwstr,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    if (instance.0 as isize) <= 32 {
        Err(format!(
            "ShellExecuteW failed for '{}' (code {})",
            target,
            instance.0 as isize
        ))
    } else {
        Ok(())
    }
}

pub fn execute_launcher(item: &LauncherItem) -> Result<(), String> {
    validate_launcher_item(item)?;
    let target = item.target.trim();
    let args = item
        .args
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match item.kind {
        LauncherKind::Url => shell_execute_open(target, None),
        LauncherKind::App => shell_execute_open(target, args),
        LauncherKind::Command => {
            let full_cmd = match args {
                Some(a) => format!("{target} {a}"),
                None => target.to_string(),
            };
            Command::new("cmd.exe")
                .args(["/C", &full_cmd])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Failed to spawn command '{}': {e}", item.label))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::validate_launcher_item;
    use crate::config::{LauncherItem, LauncherKind};

    fn make_item(kind: LauncherKind, target: &str, args: Option<&str>) -> LauncherItem {
        LauncherItem {
            id: "test".to_string(),
            label: "Test".to_string(),
            kind,
            target: target.to_string(),
            args: args.map(str::to_string),
            badge: None,
            accent: None,
        }
    }

    #[test]
    fn validates_app_url_and_command() {
        assert!(validate_launcher_item(&make_item(LauncherKind::App, "wt.exe", None)).is_ok());
        assert!(
            validate_launcher_item(&make_item(
                LauncherKind::Url,
                "https://example.com",
                None
            ))
            .is_ok()
        );
        assert!(
            validate_launcher_item(&make_item(
                LauncherKind::Url,
                "ms-settings:display",
                None
            ))
            .is_ok()
        );
        assert!(
            validate_launcher_item(&make_item(
                LauncherKind::Command,
                "echo",
                Some("hello")
            ))
            .is_ok()
        );
    }

    #[test]
    fn rejects_empty_invalid_url_and_nul() {
        assert!(validate_launcher_item(&make_item(LauncherKind::App, "   ", None)).is_err());
        assert!(
            validate_launcher_item(&make_item(LauncherKind::Url, "ftp://bad.host", None)).is_err()
        );
        assert!(
            validate_launcher_item(&make_item(
                LauncherKind::Url,
                "https://bad host.com",
                None
            ))
            .is_err()
        );
        assert!(
            validate_launcher_item(&make_item(LauncherKind::Command, "echo\0bad", None)).is_err()
        );
    }
}
