//! Shortcut actions (BLUEPRINT 7.5, M6.3 first part): `launch`, `keys` and `text`.
//!
//! What each action does is written in the `actions` config file on the PC, in the entry's `options`. The phone
//! sends only the action id; any `args` it sends are ignored. Nothing here goes through a shell: a program is
//! started with `CreateProcess` semantics (`std::process::Command`) from an absolute `.exe` path and an argument
//! list taken from config.
//!
//! ```toml
//! [[actions]]
//! id = "app.notepad"
//! kind = "launch"
//! [actions.options]
//! program = 'C:\Windows\System32\notepad.exe'
//! args = ["notes.txt"]
//! cwd = 'C:\Users\me'        # optional
//!
//! [[actions]]
//! id = "key.newtab"
//! kind = "keys"
//! options = { keys = "ctrl+shift+t" }
//!
//! [[actions]]
//! id = "type.mail"
//! kind = "text"
//! options = { text = "me@example.com" }
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use super::PlatformError;
use crate::actions::{ActionError, ActionSpec};

/// Most arguments a launch entry may carry.
pub const MAX_ARGS: usize = 32;
/// Longest single argument, in bytes.
pub const MAX_ARG_LEN: usize = 2048;
/// Longest text a `text` action types, in characters.
pub const MAX_TEXT_CHARS: usize = 500;

/// Starts programs. Returns the process id.
pub trait Launcher: Send + Sync {
    fn launch(
        &self,
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
    ) -> Result<u32, PlatformError>;
}

/// Sends keyboard input to the foreground window.
pub trait KeyInput: Send + Sync {
    /// Press `vks` (Windows virtual-key codes) in order, then release them in reverse order.
    fn chord(&self, vks: &[u16]) -> Result<(), PlatformError>;
    /// Type `text` as Unicode characters.
    fn text(&self, text: &str) -> Result<(), PlatformError>;
}

/// Launches with `std::process::Command`: no shell, no inherited handles, not waited for.
#[derive(Debug, Default)]
pub struct StdLauncher;

impl Launcher for StdLauncher {
    fn launch(
        &self,
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
    ) -> Result<u32, PlatformError> {
        let mut cmd = std::process::Command::new(program);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        let child = cmd
            .spawn()
            .map_err(|e| PlatformError::Os(format!("cannot start the program: {e}")))?;
        // Dropping the handle does not stop the process. Nothing waits for it.
        Ok(child.id())
    }
}

/// `SendInput` through `rd-platform-windows`.
#[cfg(windows)]
#[derive(Debug, Default)]
pub struct WindowsInput;

#[cfg(windows)]
fn input_err(e: rd_platform_windows::Error) -> PlatformError {
    match e {
        rd_platform_windows::Error::NotAvailable(m) => PlatformError::NotAvailable(m),
        rd_platform_windows::Error::Os(m) => PlatformError::Os(m),
    }
}

#[cfg(windows)]
impl KeyInput for WindowsInput {
    fn chord(&self, vks: &[u16]) -> Result<(), PlatformError> {
        rd_platform_windows::input::send_chord(vks).map_err(input_err)
    }

    fn text(&self, text: &str) -> Result<(), PlatformError> {
        rd_platform_windows::input::send_text(text).map_err(input_err)
    }
}

const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_LWIN: u16 = 0x5B;

fn modifier(name: &str) -> Option<u16> {
    Some(match name {
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" | "meta" | "super" => VK_LWIN,
        _ => return None,
    })
}

fn named_key(name: &str) -> Option<u16> {
    Some(match name {
        "enter" | "return" => 0x0D,
        "esc" | "escape" => 0x1B,
        "tab" => 0x09,
        "space" => 0x20,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "printscreen" => 0x2C,
        "volumemute" => 0xAD,
        "volumedown" => 0xAE,
        "volumeup" => 0xAF,
        "nexttrack" => 0xB0,
        "prevtrack" => 0xB1,
        "playpause" => 0xB3,
        _ => return None,
    })
}

fn plain_key(name: &str) -> Option<u16> {
    let b = name.as_bytes();
    match b {
        [c @ b'a'..=b'z'] => Some(u16::from(*c - b'a') + 0x41),
        [c @ b'0'..=b'9'] => Some(u16::from(*c - b'0') + 0x30),
        [b'f', rest @ ..] if !rest.is_empty() => {
            let n: u16 = name[1..].parse().ok()?;
            (1..=24).contains(&n).then(|| 0x6F + n)
        }
        _ => named_key(name),
    }
}

/// `"ctrl+shift+t"` to virtual-key codes: up to four distinct modifiers, then exactly one key.
pub fn parse_chord(text: &str) -> Result<Vec<u16>, String> {
    let lower = text.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('+').map(str::trim).collect();
    let Some((key, mods)) = parts.split_last() else {
        return Err("keys is empty".into());
    };
    let mut out = Vec::with_capacity(parts.len());
    for m in mods {
        let vk = modifier(m)
            .ok_or_else(|| format!("`{m}` is not a modifier (ctrl, shift, alt, win)"))?;
        if out.contains(&vk) {
            return Err(format!("modifier `{m}` is repeated"));
        }
        out.push(vk);
    }
    let vk = plain_key(key).ok_or_else(|| format!("unknown key `{key}`"))?;
    out.push(vk);
    Ok(out)
}

/// A validated `launch` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

fn invalid(m: impl Into<String>) -> ActionError {
    ActionError::InvalidArgs(m.into())
}

/// Extensions that make Windows run an interpreter (and re-parse the arguments) instead of the file itself.
const SCRIPT_EXTENSIONS: &[&str] = &[
    "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "lnk", "com", "scr", "msi", "hta",
];

fn check_program(program: &str) -> Result<PathBuf, ActionError> {
    if program.is_empty() || program.contains('\0') {
        return Err(invalid("options.program must be a path"));
    }
    let path = PathBuf::from(program);
    if !path.is_absolute() || program.starts_with(r"\\") || program.starts_with("//") {
        return Err(invalid(
            "options.program must be a full local path such as C:\\Windows\\System32\\notepad.exe",
        ));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map_or_else(String::new, str::to_ascii_lowercase);
    if SCRIPT_EXTENSIONS.contains(&ext.as_str()) || (cfg!(windows) && ext != "exe") {
        return Err(invalid("options.program must be an .exe file"));
    }
    Ok(path)
}

impl LaunchSpec {
    /// Read `program`, `args` and `cwd` from the action's `options`.
    pub fn from_options(options: &Value) -> Result<Self, ActionError> {
        let program = options
            .get("program")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("launch needs options.program in the actions file"))?;
        let program = check_program(program)?;
        let args = match options.get("args") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) => {
                if a.len() > MAX_ARGS {
                    return Err(invalid(format!(
                        "options.args has more than {MAX_ARGS} items"
                    )));
                }
                a.iter()
                    .map(|v| match v.as_str() {
                        Some(s) if s.len() <= MAX_ARG_LEN && !s.contains('\0') => Ok(s.to_owned()),
                        _ => Err(invalid("options.args must be short text items")),
                    })
                    .collect::<Result<_, _>>()?
            }
            Some(_) => return Err(invalid("options.args must be a list of text")),
        };
        let cwd = match options.get("cwd") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if Path::new(s).is_absolute() && !s.contains('\0') => {
                Some(PathBuf::from(s))
            }
            Some(_) => return Err(invalid("options.cwd must be a full path")),
        };
        Ok(Self { program, args, cwd })
    }
}

/// Text of a `text` action.
pub fn text_option(options: &Value) -> Result<&str, ActionError> {
    let t = options
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("text needs options.text in the actions file"))?;
    if t.is_empty() || t.chars().count() > MAX_TEXT_CHARS || t.contains('\0') {
        return Err(invalid(format!(
            "options.text must be 1 to {MAX_TEXT_CHARS} characters"
        )));
    }
    Ok(t)
}

/// Chord of a `keys` action.
pub fn keys_option(options: &Value) -> Result<Vec<u16>, ActionError> {
    let k = options
        .get("keys")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("keys needs options.keys in the actions file"))?;
    parse_chord(k).map_err(invalid)
}

/// Kinds this module handles.
pub fn handles(kind: &str) -> bool {
    matches!(kind, "launch" | "keys" | "text") || super::macros::KINDS.contains(&kind)
}

fn map_err(e: PlatformError) -> ActionError {
    match e {
        PlatformError::NotSupported => {
            ActionError::NotAvailable("this is not supported on this system".into())
        }
        PlatformError::NotAvailable(m) => ActionError::NotAvailable(m),
        PlatformError::Os(m) => ActionError::Failed(m),
    }
}

/// Runs `launch`, `keys` and `text` entries on the platform adapters.
#[derive(Clone)]
pub struct ShortcutExecutor {
    pub(super) launcher: Option<Arc<dyn Launcher>>,
    pub(super) input: Option<Arc<dyn KeyInput>>,
    /// State of `cycle`, `toggle` and `number` actions.
    pub(super) state: Arc<super::macros::ActionState>,
}

impl ShortcutExecutor {
    pub fn new(launcher: Option<Arc<dyn Launcher>>, input: Option<Arc<dyn KeyInput>>) -> Self {
        Self {
            launcher,
            input,
            state: Arc::default(),
        }
    }

    /// Validate `spec` and run it on a blocking thread (both OS calls block briefly). `args` from the phone are
    /// not looked at.
    pub async fn run(&self, spec: &ActionSpec) -> Result<(), ActionError> {
        self.run_with(spec, &Value::Null).await
    }

    /// Like [`run`](Self::run). `args` is only read by `toggle` and `number`, as one typed value.
    pub async fn run_with(&self, spec: &ActionSpec, args: &Value) -> Result<(), ActionError> {
        let this = self.clone();
        let (id, kind, options, args) = (
            spec.id.clone(),
            spec.kind.clone(),
            spec.options.clone(),
            args.clone(),
        );
        tokio::task::spawn_blocking(move || this.run_blocking(&id, &kind, &options, &args))
            .await
            .map_err(|e| ActionError::Failed(e.to_string()))?
    }

    fn run_blocking(
        &self,
        id: &str,
        kind: &str,
        options: &Value,
        args: &Value,
    ) -> Result<(), ActionError> {
        let unavailable = || map_err(PlatformError::NotSupported);
        match kind {
            "launch" => {
                let spec = LaunchSpec::from_options(options)?;
                let launcher = self.launcher.as_deref().ok_or_else(unavailable)?;
                if !spec.program.is_file() {
                    return Err(ActionError::NotAvailable(format!(
                        "program not found: {}",
                        spec.program.display()
                    )));
                }
                let pid = launcher
                    .launch(&spec.program, &spec.args, spec.cwd.as_deref())
                    .map_err(map_err)?;
                tracing::info!(pid, program = %spec.program.display(), "launched a program");
                Ok(())
            }
            "keys" => {
                let chord = keys_option(options)?;
                self.input
                    .as_deref()
                    .ok_or_else(unavailable)?
                    .chord(&chord)
                    .map_err(map_err)
            }
            "text" => {
                let text = text_option(options)?;
                self.input
                    .as_deref()
                    .ok_or_else(unavailable)?
                    .text(text)
                    .map_err(map_err)
            }
            other => self.run_composite(id, other, options, args),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::actions::Risk;

    #[derive(Default)]
    struct Fake {
        log: Mutex<Vec<String>>,
    }

    impl Launcher for Fake {
        fn launch(&self, p: &Path, a: &[String], c: Option<&Path>) -> Result<u32, PlatformError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("launch {} {a:?} {c:?}", p.display()));
            Ok(7)
        }
    }

    impl KeyInput for Fake {
        fn chord(&self, vks: &[u16]) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("chord {vks:x?}"));
            Ok(())
        }
        fn text(&self, t: &str) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("text {t}"));
            Ok(())
        }
    }

    fn spec(kind: &str, options: Value) -> ActionSpec {
        ActionSpec {
            id: "x".into(),
            label: None,
            risk: Risk::Confirm,
            kind: kind.into(),
            enabled: None,
            max_per_sec: None,
            options,
        }
    }

    fn exe_path() -> String {
        std::env::current_exe().unwrap().display().to_string()
    }

    fn executor(fake: &Arc<Fake>) -> ShortcutExecutor {
        ShortcutExecutor::new(Some(fake.clone()), Some(fake.clone()))
    }

    #[test]
    fn chords_parse_to_virtual_keys() {
        assert_eq!(parse_chord("ctrl+shift+t").unwrap(), [0x11, 0x10, 0x54]);
        assert_eq!(parse_chord("Win+D").unwrap(), [0x5B, 0x44]);
        assert_eq!(parse_chord("f5").unwrap(), [0x74]);
        assert_eq!(parse_chord("alt + F4").unwrap(), [0x12, 0x73]);
        assert_eq!(parse_chord("ctrl+7").unwrap(), [0x11, 0x37]);
        assert_eq!(parse_chord("playpause").unwrap(), [0xB3]);
        for bad in [
            "",
            "ctrl+",
            "ctrl+ctrl+a",
            "a+b",
            "f25",
            "f0",
            "ctrl+shift",
            "hyper+a",
            "ctrl++a",
        ] {
            assert!(parse_chord(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[tokio::test]
    async fn launch_runs_the_configured_program_with_configured_args_only() {
        let fake = Arc::new(Fake::default());
        let s = spec(
            "launch",
            json!({"program": exe_path(), "args": ["a b", "--x"]}),
        );
        executor(&fake).run(&s).await.unwrap();
        let log = fake.log.lock().unwrap().clone();
        assert_eq!(log.len(), 1);
        assert!(log[0].ends_with(r#"["a b", "--x"] None"#), "{log:?}");
    }

    // Uses Windows paths: on other systems C:\... is not an absolute path.
    #[cfg(windows)]
    #[tokio::test]
    async fn launch_refuses_what_the_config_may_not_name() {
        let fake = Arc::new(Fake::default());
        let ex = executor(&fake);
        let bad = [
            json!({}),
            json!({"program": ""}),
            json!({"program": "notepad.exe"}),
            json!({"program": r"..\notepad.exe"}),
            json!({"program": r"\\server\share\tool.exe"}),
            json!({"program": r"C:\Windows\System32\cmd.exe /c calc"}),
            json!({"program": r"C:\x\run.bat"}),
            json!({"program": r"C:\x\run.ps1"}),
            json!({"program": r"C:\x\link.lnk"}),
            json!({"program": exe_path(), "args": "one string"}),
            json!({"program": exe_path(), "args": [1]}),
            json!({"program": exe_path(), "cwd": "relative"}),
        ];
        for options in bad {
            let e = ex.run(&spec("launch", options.clone())).await.unwrap_err();
            // `cmd.exe /c calc` is one odd file name, so it fails as missing, not as invalid; it must not run.
            assert!(
                matches!(
                    e,
                    ActionError::InvalidArgs(_) | ActionError::NotAvailable(_)
                ),
                "{options} -> {e:?}"
            );
        }
        let missing = spec(
            "launch",
            json!({"program": r"C:\definitely\missing\app.exe"}),
        );
        assert_eq!(ex.run(&missing).await.unwrap_err().code(), "not_available");
        assert!(
            fake.log.lock().unwrap().is_empty(),
            "nothing may have launched"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn launch_refuses_what_the_config_may_not_name_unix() {
        let fake = Arc::new(Fake::default());
        let ex = executor(&fake);
        let bad = [
            json!({}),
            json!({"program": ""}),
            json!({"program": "tool"}),
            json!({"program": "../tool"}),
            json!({"program": "//server/share/tool"}),
            json!({"program": "/x/run.sh", "args": "one string"}),
            json!({"program": "/x/run.bat"}),
            json!({"program": "/x/run.ps1"}),
            json!({"program": "/bin/true", "args": [1]}),
            json!({"program": "/bin/true", "cwd": "relative"}),
        ];
        for options in bad {
            let e = ex.run(&spec("launch", options.clone())).await.unwrap_err();
            assert!(
                matches!(
                    e,
                    ActionError::InvalidArgs(_) | ActionError::NotAvailable(_)
                ),
                "{options} -> {e:?}"
            );
        }
        let missing = spec("launch", json!({"program": "/definitely/missing/app"}));
        assert_eq!(ex.run(&missing).await.unwrap_err().code(), "not_available");
        assert!(
            fake.log.lock().unwrap().is_empty(),
            "nothing may have launched"
        );
    }

    #[tokio::test]
    async fn keys_and_text_reach_the_input_adapter() {
        let fake = Arc::new(Fake::default());
        let ex = executor(&fake);
        ex.run(&spec("keys", json!({"keys": "ctrl+c"})))
            .await
            .unwrap();
        ex.run(&spec("text", json!({"text": "héllo"})))
            .await
            .unwrap();
        assert_eq!(*fake.log.lock().unwrap(), ["chord [11, 43]", "text héllo"]);
        let too_long = "x".repeat(MAX_TEXT_CHARS + 1);
        for (kind, options) in [
            ("keys", json!({"keys": "bogus"})),
            ("keys", json!({})),
            ("text", json!({"text": ""})),
            ("text", json!({"text": too_long})),
            ("text", json!({})),
        ] {
            let e = ex.run(&spec(kind, options)).await.unwrap_err();
            assert_eq!(e.code(), "invalid_args", "{kind}");
        }
        assert_eq!(fake.log.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn missing_adapters_report_not_available() {
        let ex = ShortcutExecutor::new(None, None);
        for s in [
            spec("launch", json!({"program": exe_path()})),
            spec("keys", json!({"keys": "a"})),
            spec("text", json!({"text": "a"})),
        ] {
            assert_eq!(ex.run(&s).await.unwrap_err().code(), "not_available");
        }
    }

    #[test]
    fn registry_raises_shortcut_kinds_to_confirm() {
        let data = json!({"actions": [
            {"id": "a", "kind": "launch", "options": {"program": "C:\\x.exe"}},
            {"id": "b", "kind": "keys", "options": {"keys": "a"}},
            {"id": "c", "kind": "text", "risk": "dangerous", "enabled": true},
            {"id": "d", "kind": "noop"},
        ]});
        let specs = crate::actions::parse_registry(&data).unwrap();
        let risks: Vec<Risk> = specs.iter().map(|s| s.risk).collect();
        assert_eq!(
            risks,
            [Risk::Confirm, Risk::Confirm, Risk::Dangerous, Risk::Safe]
        );
    }

    /// Real OS: launch notepad from an allow-listed config entry through the real launcher, then kill it.
    /// Run with `cargo test -p rustydeck-agent -- --ignored real_launch`.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "starts a real notepad.exe window"]
    async fn real_launch_notepad_from_config_and_kill_it() {
        struct Recording(Mutex<Option<u32>>);
        impl Launcher for Recording {
            fn launch(
                &self,
                p: &Path,
                a: &[String],
                c: Option<&Path>,
            ) -> Result<u32, PlatformError> {
                let pid = StdLauncher.launch(p, a, c)?;
                *self.0.lock().unwrap() = Some(pid);
                Ok(pid)
            }
        }
        // The modern Notepad hands off to a package process, so the launched pid may exit at once. Kill every
        // notepad that did not exist before the launch (never one the user already had open).
        fn notepads() -> std::collections::BTreeSet<u32> {
            let out = std::process::Command::new("tasklist")
                .args(["/FI", "IMAGENAME eq notepad.exe", "/FO", "CSV", "/NH"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| l.split("\",\"").nth(1)?.parse().ok())
                .collect()
        }
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let notepad = format!(r"{root}\System32\notepad.exe");
        let before = notepads();
        let rec = Arc::new(Recording(Mutex::new(None)));
        let ex = ShortcutExecutor::new(Some(rec.clone()), None);
        ex.run(&spec("launch", json!({"program": notepad})))
            .await
            .unwrap();
        let pid = rec.0.lock().unwrap().expect("a pid");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let mut started = notepads();
        started.retain(|p| !before.contains(p));
        for p in &started {
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &p.to_string(), "/T", "/F"])
                .output();
        }
        println!("launched pid {pid}; new notepad processes killed: {started:?}");
        assert!(pid > 0);
    }
}
