// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent over `MemHost`, with the subagent in memory, for
//! tools/snmptest: `cargo run -p snmp --example memagent -- [PORT
//! [TRAPPORT]]` (16100 and 16200 by default). Traps go to TRAPPORT on
//! 127.0.0.1 as v2c `public`; the fixture's users and communities answer
//! (`snmp::agent::testing::config`).

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use snmp::agent::sub::pipe::pipe;
use snmp::agent::sub::{Hub, Subagent};
use snmp::agent::testing::{config, engine_id, host_with_port};
use snmp::agent::trap::UdpNotifier;
use snmp::agent::udp::Listener;
use snmp::agent::{Agent, TrapSecurity, TrapTarget};
use snmp::engine::Engine;
use snmp::msg::Version;

fn main() {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().and_then(|a| a.parse().ok()).unwrap_or(16100);
    let trap_port: u16 = args.next().and_then(|a| a.parse().ok()).unwrap_or(16200);
    let sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).expect("the agent's port");
    let mut cfg = config();
    cfg.attrs.auth_traps = true;
    let target = TrapTarget {
        addr: SocketAddr::from((Ipv4Addr::LOCALHOST, trap_port)),
        security: TrapSecurity::Community {
            version: Version::V2c,
            community: b"public".to_vec(),
        },
        inform: false,
    };
    cfg.attrs.trap_managers = vec![target.clone()];
    let mut agent = Agent::new(
        cfg,
        Engine::new(engine_id(), 1),
        Box::new(host_with_port(port)),
    )
    .expect("the agent");
    agent.set_notifier(Box::new(UdpNotifier::new(
        Arc::clone(agent.state()),
        vec![target],
    )));
    let hub = Hub::new(5, 60);
    agent.attach(Arc::clone(&hub));
    let (ours, theirs) = pipe();
    std::thread::spawn(move || {
        let mut s = Subagent::new(Box::new(host_with_port(port))).expect("the subagent");
        s.serve(theirs, 0)
    });
    hub.accept(ours).expect("the subagent registers");
    let listener = Listener::new(vec![sock]).expect("the listener");
    println!("memagent on 127.0.0.1:{port}, traps to 127.0.0.1:{trap_port}");
    agent.started(true);
    while listener.serve(&mut agent, Duration::from_millis(100)) {}
}
