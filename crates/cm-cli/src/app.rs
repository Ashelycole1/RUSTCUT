//! `cinemind app`: the editor as a desktop app.
//!
//! The editor is served locally and shown in a chromeless window from an
//! installed Chromium browser (Edge, Chrome, Chromium, Brave) with its own
//! profile, so it has its own taskbar entry and none of the browser's tabs or
//! toolbars. When the last editor window closes, the app exits. No webview
//! dependency, nothing to bundle: the same binary is the server and the app.

use cm_server::Server;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

pub(crate) fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// A Chromium-family browser that supports `--app`.
pub fn find_browser() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("CINEMIND_BROWSER") {
        return Some(PathBuf::from(p));
    }
    let mut c: Vec<PathBuf> = vec![];
    if cfg!(windows) {
        for base in ["ProgramFiles(x86)", "ProgramFiles", "LocalAppData"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
        {
            c.push(base.join("Microsoft/Edge/Application/msedge.exe"));
            c.push(base.join("Google/Chrome/Application/chrome.exe"));
            c.push(base.join("BraveSoftware/Brave-Browser/Application/brave.exe"));
            c.push(base.join("Chromium/Application/chrome.exe"));
        }
    } else if cfg!(target_os = "macos") {
        for app in [
            "Google Chrome.app/Contents/MacOS/Google Chrome",
            "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "Chromium.app/Contents/MacOS/Chromium",
            "Brave Browser.app/Contents/MacOS/Brave Browser",
        ] {
            c.push(PathBuf::from("/Applications").join(app));
        }
    } else if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for exe in [
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
                "microsoft-edge",
                "brave-browser",
            ] {
                c.push(dir.join(exe));
            }
        }
    }
    c.into_iter().find(|p| p.is_file())
}

fn free_port(preferred: u16) -> u16 {
    if TcpListener::bind(("127.0.0.1", preferred)).is_ok() {
        return preferred;
    }
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(preferred)
}

/// Serve the editor and open it as an app window; return when it is closed.
pub fn run(st: cm_director::Shared, preferred_port: u16) -> Result<(), String> {
    let port = free_port(preferred_port);
    let url = format!("http://127.0.0.1:{port}");
    let srv = Server::new(st.clone(), port);
    std::thread::spawn(move || {
        if let Err(e) = srv.run() {
            eprintln!("server stopped: {e}");
            std::process::exit(1);
        }
    });
    std::thread::sleep(Duration::from_millis(300));

    match find_browser() {
        Some(b) => {
            let profile = home().join(".cinemind").join("app-profile");
            Command::new(&b)
                .arg(format!("--app={url}"))
                .arg(format!("--user-data-dir={}", profile.display()))
                .args([
                    "--window-size=1440,900",
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--disable-features=Translate",
                ])
                .spawn()
                .map_err(|e| format!("could not start {}: {e}", b.display()))?;
            eprintln!("Cinemind is open ({url}). Close its window to quit.");
        }
        None => {
            eprintln!("No Chrome, Edge or Chromium found; opening your browser instead.");
            crate::open_browser(&url);
        }
    }

    // Live as long as an editor window is connected.
    let tabs = || *st.ui.tabs.lock().unwrap();
    let start = Instant::now();
    while tabs() == 0 {
        if start.elapsed() > Duration::from_secs(90) {
            return Err(format!(
                "the editor window never connected; open {url} yourself"
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let mut closed_at: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        if tabs() > 0 {
            closed_at = None;
        } else if closed_at.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) {
            // Five quiet seconds: a reload reconnects well within that. The
            // server threads still hold the studio, so save here, not on drop.
            return st.flush();
        }
    }
}

/// Create Desktop and Start-menu shortcuts (Windows) or a launcher entry (Linux)
/// that start `cinemind app`.
pub fn install() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = home().join(".cinemind");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let icon = dir.join("cinemind.ico");
    make_icon(&icon);
    if cfg!(windows) {
        let ps = format!(
            "$s = New-Object -ComObject WScript.Shell; \
             foreach ($d in @([Environment]::GetFolderPath('Desktop'), (Join-Path ([Environment]::GetFolderPath('Programs')) '.'))) {{ \
               $l = $s.CreateShortcut((Join-Path $d 'Cinemind.lnk')); \
               $l.TargetPath = '{exe}'; $l.Arguments = 'app'; $l.WindowStyle = 7; \
               $l.WorkingDirectory = '{home}'; $l.Description = 'Cinemind, the AI-native video editor'; \
               if (Test-Path '{icon}') {{ $l.IconLocation = '{icon}' }}; $l.Save() }}",
            exe = exe.display().to_string().replace('\'', "''"),
            home = home().display().to_string().replace('\'', "''"),
            icon = icon.display().to_string().replace('\'', "''"),
        );
        let o = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
            .map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
        }
        Ok("Added Cinemind to the Desktop and the Start menu.".into())
    } else if cfg!(target_os = "macos") {
        Ok(format!(
            "On macOS, run `{} app` (or add it to Login Items / an Automator app).",
            exe.display()
        ))
    } else {
        let apps = home().join(".local/share/applications");
        std::fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
        let f = apps.join("cinemind.desktop");
        std::fs::write(
            &f,
            format!(
                "[Desktop Entry]\nType=Application\nName=Cinemind\nComment=The AI-native video editor\nExec=\"{}\" app\nTerminal=false\nCategories=AudioVideo;Video;AudioVideoEditing;\n",
                exe.display()
            ),
        )
        .map_err(|e| e.to_string())?;
        Ok(format!("Added {}", f.display()))
    }
}

/// The app icon, drawn with FFmpeg: the agent's red marker on the editor's dark ground.
fn make_icon(path: &std::path::Path) {
    let _ = cm_media::ffmpeg::run(&[
        "-y".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "color=c=black:s=256x256,format=rgba".into(),
        "-vf".into(),
        "geq=r='if(lt(hypot(X-128,Y-128),60),226,if(lt(hypot(X-128,Y-128),104),34,if(lt(hypot(X-128,Y-128),118),26,0)))':\
g='if(lt(hypot(X-128,Y-128),60),74,if(lt(hypot(X-128,Y-128),104),31,if(lt(hypot(X-128,Y-128),118),28,0)))':\
b='if(lt(hypot(X-128,Y-128),60),58,if(lt(hypot(X-128,Y-128),104),28,if(lt(hypot(X-128,Y-128),118),25,0)))':\
a='if(lt(hypot(X-128,Y-128),120),255,0)'"
            .into(),
        "-frames:v".into(),
        "1".into(),
        path.display().to_string(),
    ]);
}
