use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output};

pub const TASK_NAME: &str = "FOD FPS Overlay";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn schtasks(args: &[&str]) -> Result<Output, String> {
    hidden_command("schtasks.exe")
        .args(args)
        .output()
        .map_err(|err| err.to_string())
}

fn task_error(output: &Output) -> String {
    let mut text = String::new();
    for bytes in [&output.stderr, &output.stdout] {
        let part = String::from_utf8_lossy(bytes);
        let part = part.trim();
        if !part.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(part);
        }
    }
    if text.is_empty() {
        format!(
            "schtasks exited with code {}",
            output.status.code().unwrap_or(-1)
        )
    } else {
        text
    }
}

/// True when the FOD scheduled task is registered for the current user session.
pub fn is_registered() -> bool {
    schtasks(&["/Query", "/TN", TASK_NAME])
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Current user's SID, read from `whoami /user /fo csv /nh`. Used in the task
/// XML so the logon trigger and principal match this account exactly.
fn current_user_sid() -> Result<String, String> {
    let output = hidden_command("whoami.exe")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(task_error(&output));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let start = text
        .rfind("S-1-")
        .ok_or_else(|| "could not determine the current user SID".to_owned())?;
    let sid: String = text[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
        .collect();
    if sid.len() < 5 {
        return Err("could not determine the current user SID".to_owned());
    }
    Ok(sid)
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn task_xml(exe: &Path, sid: &str) -> String {
    let command = xml_escape(&format!("\"{}\"", exe.display()));
    let sid = xml_escape(sid);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>FOD FPS Overlay</Description>
    <URI>\{task_name}</URI>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>--autostart</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        task_name = xml_escape(TASK_NAME),
        sid = sid,
        command = command,
    )
}

/// Creates or refreshes the logon task so it always points at the current FOD.exe
/// and starts elevated without a UAC prompt in the light dormant tray mode.
/// The task is allowed on battery power and has no execution time limit because
/// the dormant tray process stays alive until the user opens the app or exits it.
pub fn install(exe: &Path) -> Result<(), String> {
    let sid = current_user_sid()?;
    let xml = task_xml(exe, &sid);
    let path = std::env::temp_dir().join(format!("fod-autostart-{}.xml", std::process::id()));
    let mut bytes = Vec::with_capacity(2 + xml.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(&path, bytes).map_err(|err| err.to_string())?;
    let path_text = path.to_string_lossy().into_owned();
    let output = schtasks(&["/Create", "/TN", TASK_NAME, "/XML", &path_text, "/F"]);
    let _ = std::fs::remove_file(&path);
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(task_error(&output)),
        Err(err) => Err(err),
    }
}

/// Removes the FOD logon task. Missing task counts as success.
pub fn remove() -> Result<(), String> {
    if !is_registered() {
        return Ok(());
    }
    let output = schtasks(&["/Delete", "/TN", TASK_NAME, "/F"])?;
    if output.status.success() {
        Ok(())
    } else {
        Err(task_error(&output))
    }
}
