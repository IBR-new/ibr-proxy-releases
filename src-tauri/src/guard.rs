// The GUI owns the only write end. EOF also arrives on SIGKILL or a crash.
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

static SYSTEM: Mutex<Option<Child>> = Mutex::new(None);

pub fn arm() -> Result<(), String> {
    let mut slot = SYSTEM.lock().unwrap();
    if let Some(child) = slot.as_mut() {
        if matches!(child.try_wait(), Ok(None)) {
            return Ok(());
        }
    }
    *slot = Some(
        Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--guard-system")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    Ok(())
}

pub fn disarm() {
    if let Some(mut child) = SYSTEM.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub fn run(mode: &str) {
    use std::io::Read;
    let closed = || {
        let _ = std::io::stdin().read(&mut [0]);
    };
    if mode == "--guard-system" {
        closed();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _ = rt.block_on(crate::ipc_client::send_request(
            ibr_proxy_shared::ipc::ServiceRequest::StopTunnel,
        ));
        return;
    }
    let Some(name) = std::env::args().nth(2) else {
        return;
    };
    if !name.starts_with("ibr-gateway-") || !name.ends_with(".json") || name.contains('/') {
        return;
    }
    let config = std::env::temp_dir().join(name);
    let Some(binary) = crate::prober::resolve_singbox_binary() else {
        return;
    };
    let mut child = Command::new(binary)
        .args(["run", "-c"])
        .arg(&config)
        .stdin(Stdio::null())
        .spawn()
        .expect("sing-box");
    let reader = std::thread::spawn(closed);
    while !reader.is_finished() {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(config);
}
