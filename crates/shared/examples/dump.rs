use ibr_proxy_shared::{ipc::TunnelStartPayload,singbox_config::build_tun_config};
fn main(){let a=std::env::args().nth(1).unwrap();
let p=TunnelStartPayload{profile:serde_json::from_value(serde_json::json!({"id":"t","name":"T","protocol":"socks5","host":a,"port":1080})).unwrap(),secret:Default::default(),system_wide:true,selected_apps:vec![],extra_process_names:vec![],extra_path_regexes:vec![],kill_switch:true};
println!("{}",build_tun_config(&p,54322,std::env::args().nth(2).is_some()));}
