use crate::Result;
use serde_json::{json, Value};
use std::{
    env,
    io::{BufRead, BufReader, Write},
    os::unix::{net::UnixStream, process::CommandExt},
    process::{Command, Stdio},
    time::Duration,
};

pub fn call(method: &str, params: Value) -> Result<Value> {
    let mut socket =
        UnixStream::connect(env::var_os("HERDR_SOCKET_PATH").ok_or("No Herdr socket")?)?;
    let timeout = Some(Duration::from_secs(5));
    socket.set_read_timeout(timeout)?;
    socket.set_write_timeout(timeout)?;
    let payload = json!({"id":"keyhints", "method":method, "params":params});
    writeln!(socket, "{payload}")?;
    let mut line = String::new();
    BufReader::new(socket).read_line(&mut line)?;
    parse_response(&line)
}

fn parse_response(line: &str) -> Result<Value> {
    let mut response: Value = serde_json::from_str(line)?;
    if let Some(error) = response.get("error") {
        return Err(error["message"]
            .as_str()
            .unwrap_or("Herdr request failed")
            .into());
    }
    response
        .get_mut("result")
        .map(Value::take)
        .ok_or_else(|| "Missing Herdr result".into())
}

fn context() -> Result<Value> {
    // Navigate can change focus without reopening Keyhints.
    let snapshot = call("session.snapshot", json!({}))?;
    let launch = env::var("HERDR_PLUGIN_CONTEXT_JSON")
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok());
    focused_context(&snapshot["snapshot"], launch)
}

fn focused_context(state: &Value, launch: Option<Value>) -> Result<Value> {
    if let Some(ctx) = launch {
        if ctx["focused_pane_id"].is_string()
            && ctx["focused_pane_id"] == state["focused_pane_id"]
            && ctx["tab_id"] == state["focused_tab_id"]
            && ctx["workspace_id"] == state["focused_workspace_id"]
        {
            return Ok(ctx);
        }
    }
    let pane = state["panes"]
        .as_array()
        .and_then(|panes| {
            panes
                .iter()
                .find(|p| p["pane_id"] == state["focused_pane_id"])
        })
        .ok_or("No focused pane")?;
    Ok(json!({
        "workspace_id":pane["workspace_id"], "tab_id":pane["tab_id"],
        "focused_pane_id":pane["pane_id"], "focused_pane_cwd":pane["cwd"]
    }))
}

pub fn current_id(resource: &str) -> Result<String> {
    let field = match resource {
        "pane" => "focused_pane_id",
        "tab" => "tab_id",
        "workspace" => "workspace_id",
        _ => return Err("Unknown target".into()),
    };
    context()?[field]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("No focused {resource}").into())
}

fn detached(command: &mut Command) -> &mut Command {
    // Closing a popup tears down its PTY. The child must survive its hangup.
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe and accesses no Rust process state.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        })
    }
}

fn shell_command(script: &str, ctx: &Value) -> Result<Command> {
    let mut command = Command::new(env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
    command.args(["-lc", script]);
    for (key, field) in [
        ("HERDR_ACTIVE_WORKSPACE_ID", "workspace_id"),
        ("HERDR_ACTIVE_TAB_ID", "tab_id"),
        ("HERDR_ACTIVE_PANE_ID", "focused_pane_id"),
    ] {
        command.env(
            key,
            ctx[field].as_str().ok_or("Missing active pane context")?,
        );
    }
    if let Some(cwd) = ctx["focused_pane_cwd"].as_str().filter(|s| !s.is_empty()) {
        command
            .current_dir(cwd)
            .env("HERDR_ACTIVE_PANE_CWD", cwd)
            .env("PWD", cwd);
    }
    Ok(command)
}

pub fn shell(script: &str) -> Result<()> {
    let mut command = shell_command(script, &context()?)?;
    detached(&mut command).spawn()?;
    Ok(())
}

pub fn in_guide() -> bool {
    env::var("HERDR_PLUGIN_ENTRYPOINT_ID").as_deref() == Ok("guide")
        && env::var("HERDR_PLUGIN_ID").as_deref() == Ok("herdr-keyhints")
}

pub fn plugin(action: &str) -> Result<()> {
    if !in_guide() {
        call("plugin.action.invoke", json!({"action_id":action}))?;
        return Ok(());
    }
    let available = call("plugin.action.list", json!({}))?;
    let found = available["actions"].as_array().is_some_and(|actions| {
        actions.iter().any(|item| {
            let Some(plugin) = item["plugin_id"].as_str() else {
                return false;
            };
            let Some(id) = item["action_id"].as_str() else {
                return false;
            };
            action == format!("{plugin}.{id}") || action == id
        })
    });
    if !found {
        return Err(format!("Plugin action unavailable: {action}").into());
    }
    start_helper(&["--handoff", action])
}

pub fn resume_navigation() -> Result<()> {
    start_helper(&["--resume-navigation"])
}

fn start_helper(args: &[&str]) -> Result<()> {
    // Wait here so normal process exit cannot race popup.close and
    // accidentally dismiss the replacement popup.
    let mut helper = Command::new(env::current_exe()?);
    let result = detached(helper.args(args))
        .stderr(Stdio::piped())
        .output()?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr)
            .trim()
            .to_owned()
            .into());
    }
    Ok(())
}

pub enum Handoff {
    Plugin(String),
    Navigate,
}

pub fn handoff(target: Handoff) -> Result<()> {
    if !in_guide() {
        return Err("Handoff requires the Keyhints popup".into());
    }
    handoff_with(target, context, call)
}

fn handoff_with(
    target: Handoff,
    context: impl FnOnce() -> Result<Value>,
    mut call: impl FnMut(&str, Value) -> Result<Value>,
) -> Result<()> {
    let (method, params) = match target {
        Handoff::Plugin(id) => (
            "plugin.action.invoke",
            json!({"action_id":id, "context":context()?}),
        ),
        Handoff::Navigate => (
            "plugin.pane.open",
            json!({
                "plugin_id":"herdr-keyhints", "entrypoint":"guide", "focus":true,
                "env":{"KEYHINTS_NAVIGATE":"1"}
            }),
        ),
    };
    call("popup.close", json!({}))?;
    let result = call(method, params);
    if let Err(error) = result {
        call(
            "notification.show",
            json!({"title":"Keyhints","body":error.to_string(),"sound":"none"}),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_preserves_script_and_active_pane_environment() {
        let ctx = json!({"workspace_id":"w2","tab_id":"w2:t1","focused_pane_id":"w2:p1","focused_pane_cwd":"/tmp/a b"});
        let script = "echo \"$HERDR_ACTIVE_PANE_ID\"\necho done";
        let command = shell_command(script, &ctx).unwrap();
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["-lc", script]);
        assert_eq!(
            command.get_current_dir().unwrap(),
            std::path::Path::new("/tmp/a b")
        );
        for (key, expected) in [
            ("HERDR_ACTIVE_WORKSPACE_ID", "w2"),
            ("HERDR_ACTIVE_TAB_ID", "w2:t1"),
            ("HERDR_ACTIVE_PANE_ID", "w2:p1"),
            ("HERDR_ACTIVE_PANE_CWD", "/tmp/a b"),
        ] {
            assert!(command
                .get_envs()
                .any(|(k, v)| k == key && v == Some(expected.as_ref())));
        }
        assert!(shell_command(script, &json!({})).is_err());
    }

    #[test]
    fn navigation_replaces_stale_launch_context() {
        let launch = json!({"focused_pane_id":"old", "tab_id":"old", "workspace_id":"old"});
        let state = json!({"focused_pane_id":"p2","focused_tab_id":"t2","focused_workspace_id":"w2",
            "panes":[{"pane_id":"p2","workspace_id":"w2","tab_id":"t2","cwd":"/tmp"}]});
        let ctx = focused_context(&state, Some(launch)).unwrap();
        assert_eq!(ctx["focused_pane_id"], "p2");
        assert_eq!(ctx["focused_pane_cwd"], "/tmp");
    }

    #[test]
    fn handoff_closes_before_invocation_and_reports_failure() {
        let mut calls = Vec::new();
        let ctx = json!({"focused_pane_id":"p1"});
        handoff_with(
            Handoff::Plugin("scope.settings".into()),
            || Ok(ctx.clone()),
            |method, params| {
                calls.push((method.to_owned(), params));
                if method == "plugin.action.invoke" {
                    return Err("disabled".into());
                }
                Ok(Value::Null)
            },
        )
        .unwrap();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].0, "popup.close");
        assert_eq!(calls[1].0, "plugin.action.invoke");
        assert_eq!(
            calls[1].1,
            json!({"action_id":"scope.settings","context":ctx})
        );
        assert_eq!(calls[2].0, "notification.show");
        assert_eq!(calls[2].1["body"], "disabled");
    }

    #[test]
    fn workspace_switch_reopens_navigation_on_the_focused_tab() {
        let mut calls = Vec::new();
        handoff_with(
            Handoff::Navigate,
            || panic!("must use destination focus"),
            |method, params| {
                calls.push((method.to_owned(), params));
                Ok(Value::Null)
            },
        )
        .unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "popup.close");
        assert_eq!(calls[1].0, "plugin.pane.open");
        assert_eq!(calls[1].1["entrypoint"], "guide");
        assert_eq!(calls[1].1["env"]["KEYHINTS_NAVIGATE"], "1");
    }

    #[test]
    fn close_failure_aborts_handoff() {
        let result = handoff_with(
            Handoff::Plugin("bar.open".into()),
            || Ok(json!({})),
            |method, _| {
                assert_eq!(method, "popup.close");
                Err("busy".into())
            },
        );
        assert!(result.is_err());
    }

    #[test]
    fn server_errors_are_readable_in_the_guide() {
        let result = parse_response(r#"{"error":{"message":"pane is gone"}}"#);
        assert_eq!(result.unwrap_err().to_string(), "pane is gone");
    }
}
