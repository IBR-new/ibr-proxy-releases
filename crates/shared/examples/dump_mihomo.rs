//! Prints the system-wide mihomo config for a SOCKS5 proxy: dump_mihomo HOST PORT
use ibr_proxy_shared::{ipc::TunnelStartPayload, mihomo_config::build_mihomo_config};

fn main() {
    let mut args = std::env::args().skip(1);
    let host = args.next().expect("host");
    let port: u16 = args.next().expect("port").parse().expect("port number");
    let payload: TunnelStartPayload = serde_json::from_value(serde_json::json!({
        "profile": {"id": "t", "name": "T", "protocol": "socks5", "host": host, "port": port, "udp_supported": true},
        "secret": {}, "system_wide": true, "selected_apps": [], "extra_process_names": [],
        "extra_path_regexes": [], "kill_switch": true
    }))
    .unwrap();
    println!("{}", build_mihomo_config(&payload, 54322, false, &[]));
}
