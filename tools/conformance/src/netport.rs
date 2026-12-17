// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Install steps 17 and 18: the response file's network keys
//! (docs/INSTALL.md, `ip-port`, `ip-line`, `ip-vlan`) and a QS/VS
//! partition's address by DHCP with no `ip`.

use std::fs;
use std::time::{Duration, Instant};

use crate::error::HarnessError;
use crate::install::{GIB, blank, report, rsp_stick};
use crate::qemu::session::Session;
use crate::qemu::{Launch, Nic};
use crate::steps::{CMD, SRC_IPL_COMPLETE, StepReport, Suite};

/// Step 17's answers: the interface on the second port, tagged.
const RSP_PORT: &str = "QS400-INSTALL-RSP 1
# the harness's install onto a named port and a VLAN
lic-option = 2
load-source = vdb
system-name = QSPORT
ip = 10.0.3.15/24
ip-port = CMN02
ip-line = LANTAG
ip-vlan = 20
qsecofr-password = Quartz1
licpgm = *NONE
";

/// Step 18's answers: no address at all.
const RSP_NONE: &str = "QS400-INSTALL-RSP 1
# the harness's partition install: no ip
lic-option = 2
load-source = vdb
system-name = QSPART
qsecofr-password = Quartz1
licpgm = *NONE
";

/// The second NIC's MAC (`n1`).
const MAC1: &str = "52:54:00:17:90:01";

fn second_nic(slot: u8) -> Nic {
    Nic {
        id: "n1".into(),
        slot,
        mac: MAC1.into(),
        net: "10.0.3.0/24".into(),
    }
}

/// The interface of the port with `mac` in `hw` and its `CMNnn`.
fn port_of(hw: &str, mac: &str) -> Option<(String, String)> {
    hw.lines()
        .filter(|l| l.starts_with("CMN") && l.contains(mac))
        .find_map(|l| {
            let name = l.split_whitespace().next()?.to_string();
            let ifname = l
                .split_whitespace()
                .skip_while(|w| *w != "port")
                .nth(1)?
                .to_string();
            Some((name, ifname))
        })
}

/// `hw` once it lists the port with `mac`.
fn hw_with(s: &mut Session, mac: &str) -> Result<String, String> {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let hw = s.command("hw", CMD)?;
        if hw.contains("Resource  Type") && port_of(&hw, mac).is_some() {
            return Ok(hw);
        }
        if Instant::now() > until {
            return Err(format!("hw shows no port {mac}:\n{hw}"));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The tagged interface active on `LANTAG` with its address on the VLAN
/// sub-interface of `ifname`.
fn tagged_active(s: &mut Session, ifname: &str) -> Result<String, String> {
    let ifc = "ifc 10.0.3.15 /24 LANTAG Active";
    let addr = format!("kernel addr {ifname}.20 10.0.3.15/24");
    let until = Instant::now() + Duration::from_secs(180);
    loop {
        let out = s.command("svc.tcp ifc", CMD)?;
        if out.contains("TCP/IP Active") && out.contains(ifc) && out.contains(&addr) {
            return Ok(out);
        }
        if Instant::now() > until {
            return Err(format!("no {ifc:?} with {addr:?}:\n{out}"));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

impl Suite {
    /// Steps 17 and 18.
    pub(crate) fn network_answers(&self) -> Result<Vec<StepReport>, HarnessError> {
        Ok(vec![self.port_and_vlan()?, self.partition_dhcp()?])
    }

    /// The media stick with `rsp` and a blank target disk.
    fn stick_and_disk(
        &self,
        step: &'static str,
        tag: &str,
        rsp: &str,
    ) -> Result<(std::path::PathBuf, std::path::PathBuf), HarnessError> {
        let iso = fs::read(self.iso.as_ref().expect("checked in new"))?;
        let stick = self.out_dir.join(format!("{tag}-stick.img"));
        let bytes = rsp_stick(&iso, rsp).map_err(|reason| HarnessError::Failed {
            step,
            reason,
            log: String::new(),
        })?;
        fs::write(&stick, bytes)?;
        let disk = self.out_dir.join(format!("{tag}-disk.img"));
        blank(&disk, 4 * GIB)?;
        Ok((stick, disk))
    }

    /// Install step 17: two NICs, the interface on the second one's
    /// resource and on VLAN 20; then the disk alone with the NICs' slots
    /// swapped, so the kernel finds them the other way round.
    fn port_and_vlan(&self) -> Result<StepReport, HarnessError> {
        let name = "17 install port and VLAN";
        let start = Instant::now();
        if self.skipped(name) {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped".into(),
            });
        }
        let (stick, disk) = self.stick_and_disk(name, "port", RSP_PORT)?;
        let install = Launch {
            image: Some(stick),
            cdrom: None,
            cdrom_first: false,
            extra_disks: vec![disk.clone()],
            nic_slot: Some(0x12),
            nics: vec![second_nic(0x13)],
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&install)?;
        let r = (|| -> Result<String, String> {
            s.expect(
                "slic: install: answers from the response file",
                self.boot_timeout,
            )?;
            s.expect("SRC C6004090", Duration::from_mins(5))?;
            s.expect(
                "slic: install: CRTLINETH LIND(LANTAG) RSRCNAME(CMN02) ONLINE(*YES)",
                Duration::from_mins(20),
            )?;
            s.expect(
                "slic: install: ADDTCPIFC INTNETADR('10.0.3.15') LIND(LANTAG 20)",
                CMD,
            )?;
            s.expect(
                "slic: install: response file applied",
                Duration::from_mins(5),
            )?;
            s.expect(SRC_IPL_COMPLETE, Duration::from_mins(5))?;
            s.expect(crate::PROMPT, CMD)?;
            let hw = hw_with(&mut s, MAC1)?;
            let (cmn, ifname) = port_of(&hw, MAC1).expect("checked");
            if cmn != "CMN02" {
                return Err(format!("the second NIC is {cmn}, not CMN02:\n{hw}"));
            }
            tagged_active(&mut s, &ifname)?;
            Ok(ifname)
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        drop(s);
        let first = match r {
            Ok(i) => i,
            Err(e) => return report(name, start, Err(e)),
        };
        // The slots swapped: the second NIC is now first on the bus.
        let swapped = Launch {
            image: Some(disk),
            cdrom: None,
            cdrom_first: false,
            nic_slot: Some(0x13),
            nics: vec![second_nic(0x12)],
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&swapped)?;
        let r = (|| -> Result<String, String> {
            s.expect(SRC_IPL_COMPLETE, self.boot_timeout * 2)?;
            s.expect(crate::PROMPT, CMD)?;
            let hw = hw_with(&mut s, MAC1)?;
            let (cmn, ifname) = port_of(&hw, MAC1).expect("checked");
            if cmn != "CMN02" {
                return Err(format!("after the swap the NIC is {cmn}, not CMN02:\n{hw}"));
            }
            tagged_active(&mut s, &ifname)?;
            Ok(format!(
                "LANTAG made on CMN02, 10.0.3.15/24 on VLAN 20 over {first}.20; \
                 the slots swapped: CMN02 kept, the interface on {ifname}.20"
            ))
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        report(name, start, r)
    }

    /// Install step 18: an automatic install in a guest dressed as a
    /// QS/VS partition, with no `ip`: the first IPL adds `*IP4DHCP` on
    /// the first port and QEMU's DHCP server leases it an address.
    fn partition_dhcp(&self) -> Result<StepReport, HarnessError> {
        let name = "18 partition DHCP";
        let start = Instant::now();
        if self.skipped(name) {
            return Ok(StepReport {
                name,
                elapsed: Duration::ZERO,
                detail: "skipped".into(),
            });
        }
        let (stick, disk) = self.stick_and_disk(name, "part", RSP_NONE)?;
        let service = self.out_dir.join("part-service.sock");
        let console = self.out_dir.join("part-console.sock");
        let _ = fs::remove_file(&service);
        let _ = fs::remove_file(&console);
        let launch = Launch {
            image: Some(stick),
            cdrom: None,
            cdrom_first: false,
            extra_disks: vec![disk],
            partition: Some((service, console)),
            ..self.launch.clone()
        };
        let mut s = Session::spawn(&launch)?;
        let r = (|| -> Result<String, String> {
            s.expect(
                "slic: install: answers from the response file",
                self.boot_timeout,
            )?;
            s.expect("SRC C6004090", Duration::from_mins(5))?;
            s.expect(
                "slic: install: ADDTCPIFC INTNETADR(*IP4DHCP) LIND(ETH0) AUTOSTART(*YES)",
                Duration::from_mins(20),
            )?;
            s.expect(
                "slic: install: response file applied",
                Duration::from_mins(5),
            )?;
            s.expect(SRC_IPL_COMPLETE, Duration::from_mins(5))?;
            s.expect(crate::PROMPT, CMD)?;
            let lease = crate::netinst::leased(&mut s)?;
            Ok(format!(
                "no ip in the response file; ETH0 made on CMN01, *IP4DHCP: {lease}"
            ))
        })()
        .map_err(|e| (e, s.log.clone()));
        s.command("pwrdwn", CMD).ok();
        s.wait_exit(Duration::from_secs(30));
        report(name, start, r)
    }
}
