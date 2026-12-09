//! The desktop-notification sink shared by the turn-end notifier and
//! `notify_wait` (#1308).
//!
//! Since #1308 this sink receives **model-authored text** (an ask_user
//! question, a bash command waiting for approval, a file-op description), so
//! the message is passed to the platform helper as **data**, never spliced
//! into a script: an environment variable for PowerShell on Windows, an
//! `on run argv` argument for `osascript` on macOS, a plain argument for
//! `notify-send` on Linux. Escaping was not enough: the Windows script used to
//! put the text inside a single-quoted PowerShell string while doubling only
//! ASCII `'`, and PowerShell also ends a single-quoted string at U+2018–U+201B,
//! so `’; <payload>; ’` in a command ran `<payload>` when the confirm prompt
//! was shown, before the user answered it.

use std::process::{Command, Stdio};

/// Environment variable the Windows toast script reads its text from.
#[cfg(any(target_os = "windows", test))]
const MESSAGE_ENV: &str = "YOYO_NOTIFY_MESSAGE";

/// Build the platform command that shows `message`, or `None` where there is
/// no supported helper.
fn desktop_command(message: &str) -> Option<Command> {
    #[cfg(target_os = "macos")]
    let cmd = Some(macos_command(message));
    #[cfg(target_os = "linux")]
    let cmd = Some(linux_command(message));
    #[cfg(target_os = "windows")]
    let cmd = Some(windows_command(message));
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let cmd = {
        let _ = message;
        None
    };
    cmd
}

/// macOS: the text reaches AppleScript as `item 1 of argv`, not as source.
#[cfg(any(target_os = "macos", test))]
fn macos_command(message: &str) -> Command {
    let mut cmd = Command::new("osascript");
    cmd.args([
        "-e",
        "on run argv",
        "-e",
        "display notification (item 1 of argv) with title \"yoyo\"",
        "-e",
        "end run",
        message,
    ]);
    cmd
}

#[cfg(target_os = "linux")]
fn linux_command(message: &str) -> Command {
    let mut cmd = Command::new("notify-send");
    cmd.arg("yoyo").arg(message);
    cmd
}

/// Windows: the script is a constant; the text is read from `$env:` at run
/// time, so no character in it can end a string literal.
#[cfg(any(target_os = "windows", test))]
fn windows_command(message: &str) -> Command {
    let script = format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
         $template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
         $textNodes = $template.GetElementsByTagName('text'); \
         $textNodes.Item(0).AppendChild($template.CreateTextNode('yoyo')) > $null; \
         $textNodes.Item(1).AppendChild($template.CreateTextNode($env:{MESSAGE_ENV})) > $null; \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($template); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('yoyo').Show($toast)"
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-Command", &script])
        .env(MESSAGE_ENV, message);
    cmd
}

/// Send `message` as a desktop notification (best-effort, fire-and-forget;
/// failures such as a missing helper are ignored).
pub(super) fn send_desktop_message(message: &str) {
    if let Some(mut cmd) = desktop_command(message) {
        let _ = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command waiting for approval that tries to break out of the old
    /// single-quoted PowerShell string with typographic quotes (U+2018–U+201B)
    /// and the ASCII ones too.
    const HOSTILE: &str =
        "yoyo is waiting: rm x \u{2019}; Start-Process calc; \u{2018} \u{201A}\u{201B} ' \" `$(whoami)\\";

    fn args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn windows_script_never_contains_the_message_and_reads_it_from_env() {
        let cmd = windows_command(HOSTILE);
        let args = args(&cmd);
        let script = args.last().unwrap();
        assert!(script.contains("$env:YOYO_NOTIFY_MESSAGE"));
        // The script is the same constant whatever the message is.
        assert_eq!(args, self::args(&windows_command("plain")));
        for a in &args {
            for q in ['\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'] {
                assert!(!a.contains(q), "smart quote reached the script: {a}");
            }
            assert!(!a.contains("Start-Process"), "payload reached argv: {a}");
        }
        let env: Vec<_> = cmd.get_envs().collect();
        assert_eq!(
            env,
            vec![(
                std::ffi::OsStr::new(MESSAGE_ENV),
                Some(std::ffi::OsStr::new(HOSTILE))
            )]
        );
    }

    #[test]
    fn macos_passes_the_message_as_argv_not_as_applescript_source() {
        let args = args(&macos_command(HOSTILE));
        // The message is exactly the last argument, verbatim; no `-e` source
        // line carries any of it.
        assert_eq!(args.last().map(String::as_str), Some(HOSTILE));
        assert_eq!(
            args.iter().filter(|a| a.contains("Start-Process")).count(),
            1
        );
        assert_eq!(args.len(), 7);
    }
}
