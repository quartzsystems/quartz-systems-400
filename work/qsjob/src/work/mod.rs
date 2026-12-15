// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Work management roles of a job process: starting other job
//! processes, the storage pools' cgroups, the subsystem monitor and the
//! routed (batch) job.

pub mod apptrc;
pub mod batch;
pub mod cgroup;
pub mod chgpwd;
pub mod consdev;
pub mod ddm;
pub mod dirsrv;
pub mod ftp;
pub mod hostsvr;
pub mod httpadm;
pub mod httpafw;
pub mod httpnav;
pub mod httpsvr;
pub mod ifsfiles;
pub mod inter;
pub mod lpd;
pub mod menu;
pub mod monitor;
pub mod netdiag;
pub mod netsvc;
pub mod netsvr;
pub mod nfs;
pub mod nsadmin;
pub mod ntp;
pub mod pwdpgm;
pub mod qap;
pub mod qsi;
pub mod scheduler;
pub mod snmp;
pub mod spawn;
pub mod sqlsrvr;
pub mod sysjob;
pub mod telnet;
pub mod tls;
pub mod web;
pub mod writer;
