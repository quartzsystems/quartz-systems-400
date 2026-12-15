// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The storage service's requests. A connection starts with `hello`;
//! every other request runs as the job that said hello, in a
//! transaction of its own the service begins and ends, so no store
//! transaction ever outlives a request.

use ipc::wire_struct;
use mi::io::{DataAreaValue, FileInfo as IoFileInfo, IoFail, IoResult, OpenSpec, OwnedRequest};
use msgf::MsgDesc;
use qap_proto::ops::develop::MemberData;
use qap_proto::ops::manage::{DiskUnits, IplStatus, PowerDown, Ptf};
use qap_proto::ops::messages::{Queue, Recipient};
use qap_proto::ops::spool::{
    ListOutputQueues, ListSpooledFiles, OutputQueues, ReadSpooledFile, SpooledData, SpooledFileId,
    SpooledFiles,
};
use qap_proto::types::{MemberName, ObjectName, SourceRecord};
use sysapi::{
    ApiFail, CommitInfo, DataArea, DepInfo, DtaqEntry, DtaqInfo, FileInfo, FormatInfo, IdxAttr,
    LocalNow, MemberInfo, ObjInfo, SysVal, UserInfo,
};
use wm::job::JobAttrs;
use wm::obj::jobq::{QJob, SbmJob};
use wm::obj::msgq::{MsgKind, QMsg};
use wm::obj::prtf::Prtf;
use wm::obj::splf::SplfAttrs;
use wm::sbs::{PoolInfo, SbsInfo, SbsState};
use wm::table::JobInfo;
use wm::wtr::{WtrDest, WtrStep};

/// What a command run in the service answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecReply {
    /// Output.
    pub text: String,
    /// The prompt the command line wants next (`sql> ` in SQL mode).
    pub prompt: String,
    /// SRC codes the command raised, for `slic` to show and log.
    pub srcs: Vec<String>,
    /// The system values, when the command changed them.
    pub sysvals: Option<Vec<u8>>,
}

wire_struct!(ExecReply {
    text,
    prompt,
    srcs,
    sysvals
});

/// What `slic` hands the service as it starts: the units, in the order
/// they were found, and the system values as the IPL set them. The
/// service answers with `Result<String, String>`: what it opened, or
/// why it could not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// Device nodes of the ASP 1 units.
    pub devices: Vec<String>,
    /// The system values blob.
    pub sysvals: Option<Vec<u8>>,
    /// The values the IPL set (`QABNORMSW`, `QIPLSTS`), never saved.
    pub system: Vec<u8>,
}

wire_struct!(Start {
    devices,
    sysvals,
    system
});

/// Index attributes, entry count and library.
pub type IdxAttrs = (IdxAttr, usize, String);

/// A message a command's processing program sent: identifier, type
/// code (`MsgType` as `QUSRJOBI` names it: 1 info, 4 completion, 5
/// diagnostic, 7 escape ...) and data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CmdMsg {
    /// `AAAnnnn`.
    pub msgid: String,
    /// The message type code.
    pub kind: u8,
    /// Substitution data.
    pub data: Vec<u8>,
}

wire_struct!(CmdMsg { msgid, kind, data });

/// A compiler's diagnostic (`compdiag::Diagnostic`) on the wire. `kind`
/// says where it points: 0 a member (`library`, `file`, `member`), 1 a
/// stream file (`path`), 2 nowhere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompileDiag {
    /// Where it points.
    pub kind: u8,
    /// The member's library.
    pub library: String,
    /// The member's source file.
    pub file: String,
    /// The member.
    pub member: String,
    /// The stream file.
    pub path: String,
    /// Line, column, end line, end column.
    pub at: (u32, u16, u32, u16),
    /// Severity.
    pub severity: u8,
    /// The message identifier.
    pub id: String,
    /// First- and second-level text.
    pub text: (String, String),
}

wire_struct!(CompileDiag {
    kind,
    library,
    file,
    member,
    path,
    at,
    severity,
    id,
    text
});

impl From<compdiag::Diagnostic> for CompileDiag {
    fn from(d: compdiag::Diagnostic) -> Self {
        let mut w = Self {
            kind: 2,
            at: (d.line, d.column, d.end_line, d.end_column),
            severity: d.severity,
            id: d.id,
            text: (d.text, d.help),
            ..Self::default()
        };
        match d.at {
            compdiag::Where::Member(m) => {
                w.kind = 0;
                w.library = m.library;
                w.file = m.file;
                w.member = m.member;
            }
            compdiag::Where::Path(p) => {
                w.kind = 1;
                w.path = p;
            }
            compdiag::Where::None => {}
        }
        w
    }
}

impl From<CompileDiag> for compdiag::Diagnostic {
    fn from(w: CompileDiag) -> Self {
        Self {
            at: match w.kind {
                0 => compdiag::Where::Member(compdiag::MemberName {
                    library: w.library,
                    file: w.file,
                    member: w.member,
                }),
                1 => compdiag::Where::Path(w.path),
                _ => compdiag::Where::None,
            },
            line: w.at.0,
            column: w.at.1,
            end_line: w.at.2,
            end_column: w.at.3,
            severity: w.severity,
            id: w.id,
            text: w.text.0,
            help: w.text.1,
        }
    }
}

/// What running a system command in the service answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CmdReply {
    /// Output for the display.
    pub text: String,
    /// Messages for the job log: completion and diagnostics, in order.
    pub messages: Vec<CmdMsg>,
    /// The escape message that ended the command, if one did.
    pub escape: Option<CmdMsg>,
    /// The parameter block back, for `RTNVAL(*YES)` parameters.
    pub segments: Vec<Option<Vec<u8>>>,
    /// The console state `exec` reports: the prompt to show next, the
    /// SRC codes raised and the system values when they changed.
    pub prompt: String,
    /// SRC codes.
    pub srcs: Vec<String>,
    /// The system values.
    pub sysvals: Option<Vec<u8>>,
    /// A call the command needs made before it can go on (an encoded
    /// `sql::exec::routine::CallPlan`): the job makes it, answers with an
    /// `Op::Called` named `midcall::ANSWER`, and reads the command's
    /// reply again. Only to `run_cmd_calling`.
    pub call: Option<Vec<u8>>,
    /// Exit point notifications the job makes after the command, each
    /// `POINT FORMAT PROFILE` (`RSTUSRPRF`'s `QIBM_QSY_RST_PROFILE`).
    pub notify: Vec<String>,
    /// A compiler command's diagnostics, in listing order
    /// (`compdiag::COMMANDS`); the job keeps them as its last compile's.
    pub diagnostics: Vec<CompileDiag>,
}

wire_struct!(CmdReply {
    text,
    messages,
    escape,
    segments,
    prompt,
    srcs,
    sysvals,
    call,
    notify,
    diagnostics
});

ipc::rpc! {
    request Request, service Service, client Client, dispatch dispatch;

    /// First request on a connection: who is speaking.
    0 => fn hello / Hello (job: JobInfo) -> Result<(), String>;
    /// First request on a secondary thread's link, instead of `hello`:
    /// a thread of active job `number`, process `pid`. The same job, its
    /// security session shared (a profile swap reaches every thread),
    /// no `QTEMP` or job log of its own; the link closing ends nothing.
    9 => fn hello_thread / HelloThread (number: u32, pid: u32) -> Result<(), String>;
    /// A service console command, run in the service.
    1 => fn exec / Exec (line: String) -> ExecReply;
    /// Checkpoint and close the store; the service exits after the
    /// answer. Only `slic` sends it.
    2 => fn close / Close () -> Result<String, String>;
    /// Nothing; proves the service is up.
    3 => fn ping / Ping () -> ();
    /// A job number for a new job: the next after the last one
    /// handed out, skipping numbers in use. Kept in the store.
    4 => fn job_number / JobNumber () -> Result<u32, String>;
    /// Set the job's status (`Status::byte`) and function. The answer:
    /// whether the job holds an activity level in its pool now: a
    /// runnable status takes one if one is free, a wait gives it up.
    5 => fn set_status / SetStatus (status: u8, function: String) -> bool;
    /// Every active job.
    6 => fn active_jobs / ActiveJobs () -> Vec<JobInfo>;
    /// The job's own attributes (`RTVJOBA`).
    7 => fn rtvjoba / Rtvjoba () -> JobAttrs;
    /// `CHGJOB`: `job` is `number/user/name`, or blank for the job
    /// itself; each change is a keyword and its value.
    8 => fn chgjob / Chgjob (job: String, changes: Vec<(String, String)>) -> Result<(), String>;

    /// A `*PGM` (kind 0) or `*SRVPGM` (kind 1) the job may call: its
    /// encoded object, name and the library it was found in; else
    /// `MCH3401` (not found) or `MCH1001` (not authorized).
    10 => fn program / Program (name: String, lib: String, kind: u8) -> Result<(Vec<u8>, String, String), String>;
    /// A system pointer's identifier for `lib/name` of a type.
    11 => fn resolve / Resolve (name: String, lib: String, ty: String) -> Option<u64>;
    /// The `(name, library)` an identifier names.
    12 => fn by_id / ById (id: u64) -> Option<(String, String)>;

    /// A user space's bytes.
    20 => fn us_load / UsLoad (name: String, lib: String) -> Option<Vec<u8>>;
    /// Write a user space back.
    21 => fn us_store / UsStore (name: String, lib: String, data: Vec<u8>) -> bool;
    /// Create a user space; the message identifier on failure.
    22 => fn us_create / UsCreate (name: String, lib: String, size: u64, init: u8, text: String) -> Result<(), String>;
    /// Delete a user space.
    23 => fn us_delete / UsDelete (name: String, lib: String) -> bool;
    /// The library a user space was found in.
    24 => fn us_library_of / UsLibraryOf (name: String, lib: String) -> Option<String>;

    /// A message description.
    30 => fn describe / Describe (msgid: String, msgf: String, lib: String) -> Option<MsgDesc>;

    /// `dtaara.lock`.
    40 => fn da_lock / DaLock (name: String, lib: String) -> Result<(), IoFail>;
    /// `dtaara.unlock`.
    41 => fn da_unlock / DaUnlock (name: String, lib: String) -> Result<(), IoFail>;
    /// `dtaara.read`.
    42 => fn da_read / DaRead (name: String, lib: String) -> Result<DataAreaValue, IoFail>;
    /// `dtaara.write`.
    43 => fn da_write / DaWrite (name: String, lib: String, value: DataAreaValue) -> Result<(), IoFail>;
    /// `dtaq.snd`.
    44 => fn dq_send / DqSend (name: String, lib: String, data: Vec<u8>) -> Result<(), IoFail>;
    /// `dtaq.rcv`, without waiting: the job waits between tries.
    45 => fn dq_receive / DqReceive (name: String, lib: String) -> Result<Option<Vec<u8>>, IoFail>;

    /// Open a file.
    50 => fn open / Open (spec: OpenSpec) -> Result<(u32, IoFileInfo), IoFail>;
    /// A record operation.
    51 => fn io / Io (handle: u32, req: OwnedRequest) -> IoResult;
    /// Close a file.
    52 => fn close_file / CloseFile (handle: u32) -> IoResult;
    /// `COMMIT` or `ROLBK` of the job's files (`IoSource::commit`).
    54 => fn io_commit / IoCommit (rollback: bool, actgrp: String) -> Option<Result<(), IoFail>>;
    /// An embedded SQL statement (`sql::embed`): the scope, the
    /// encoded descriptor and the inputs; the reply in its wire form.
    53 => fn sql_run / SqlRun (scope: String, desc: String, inputs: Vec<(u8, String)>) -> sql::embed::WireReply;

    /// `Provider::list_objects`.
    60 => fn list_objects / ListObjects (lib: String, name: String, ty: String) -> Vec<ObjInfo>;
    /// `Provider::object`.
    61 => fn object / Object (lib: String, name: String, ty: String) -> Option<ObjInfo>;
    /// `Provider::change_object`.
    62 => fn change_object / ChangeObject (lib: String, name: String, ty: String, text: Option<String>, user_attr: Option<String>) -> Result<String, ApiFail>;
    /// `Provider::rename_object`.
    63 => fn rename_object / RenameObject (lib: String, name: String, ty: String, new_lib: String, new_name: String, replace: bool) -> Result<String, ApiFail>;
    /// `Provider::usridx_create`.
    64 => fn usridx_create / UsridxCreate (lib: String, name: String, attr: IdxAttr) -> Result<(), ApiFail>;
    /// `Provider::usridx_delete`.
    65 => fn usridx_delete / UsridxDelete (lib: String, name: String) -> Result<(), ApiFail>;
    /// `Provider::usridx_add`.
    66 => fn usridx_add / UsridxAdd (lib: String, name: String, entries: Vec<Vec<u8>>, replace: bool) -> Result<usize, ApiFail>;
    /// `Provider::usridx_find`.
    67 => fn usridx_find / UsridxFind (lib: String, name: String, rule: u32, key: Vec<u8>, key2: Vec<u8>, max: usize, remove: bool) -> Result<Vec<Vec<u8>>, ApiFail>;
    /// `Provider::usridx_attrs`.
    68 => fn usridx_attrs / UsridxAttrs (lib: String, name: String) -> Result<IdxAttrs, ApiFail>;
    /// `Provider::dtaq_send`.
    69 => fn api_dtaq_send / ApiDtaqSend (lib: String, name: String, key: Vec<u8>, data: Vec<u8>, sender: String) -> Result<(), ApiFail>;
    /// `Provider::dtaq_receive`, without waiting.
    70 => fn api_dtaq_receive / ApiDtaqReceive (lib: String, name: String, order: String, key: Vec<u8>, remove: bool) -> Result<Option<DtaqEntry>, ApiFail>;
    /// `Provider::dtaq_clear`.
    71 => fn api_dtaq_clear / ApiDtaqClear (lib: String, name: String, order: String, key: Vec<u8>) -> Result<(), ApiFail>;
    /// `Provider::dtaq_describe`.
    72 => fn api_dtaq_describe / ApiDtaqDescribe (lib: String, name: String) -> Result<DtaqInfo, ApiFail>;
    /// `Provider::dtaq_entries`.
    73 => fn api_dtaq_entries / ApiDtaqEntries (lib: String, name: String) -> Result<Vec<DtaqEntry>, ApiFail>;
    /// `Provider::dtaara_read`.
    74 => fn api_dtaara_read / ApiDtaaraRead (lib: String, name: String) -> Result<DataArea, ApiFail>;
    /// `Provider::dtaara_write`.
    75 => fn api_dtaara_write / ApiDtaaraWrite (lib: String, name: String, start: usize, bytes: Vec<u8>) -> Result<(), ApiFail>;
    /// `Provider::sysval`.
    76 => fn sysval / Sysval (name: String) -> Option<SysVal>;
    /// `Provider::netattr`.
    77 => fn netattr / Netattr (name: String) -> Option<SysVal>;
    /// `Provider::now`.
    78 => fn now / Now () -> LocalNow;
    /// `Provider::check_command`.
    79 => fn check_command / CheckCommand (text: String) -> Result<(), ApiFail>;
    /// `Provider::file`.
    80 => fn file / File (lib: String, name: String) -> Option<FileInfo>;
    /// `Provider::members`.
    81 => fn members / Members (lib: String, name: String) -> Vec<MemberInfo>;
    /// `Provider::formats`.
    82 => fn formats / Formats (lib: String, name: String) -> Vec<FormatInfo>;
    /// `Provider::dependents`.
    83 => fn dependents / Dependents (lib: String, name: String, member: String) -> Vec<DepInfo>;
    /// `Provider::commit_info`.
    84 => fn commit_info / CommitInfoReq () -> Option<CommitInfo>;
    /// `Provider::user_info`.
    85 => fn user_info / UserInfoReq (name: String) -> Option<UserInfo>;

    /// Send to a message queue (`LIB/NAME`, `*SYSOPR`); the key. The
    /// service fills in the sending job.
    90 => fn msgq_send / MsgqSend (queue: String, msg: QMsg) -> Result<u32, String>;
    /// Receive from a queue without waiting: the oldest new message of
    /// a kind, or the keyed one; removed when `remove`.
    91 => fn msgq_receive / MsgqReceive (queue: String, kind: Option<MsgKind>, key: Option<u32>, remove: bool) -> Result<Option<QMsg>, String>;
    /// Answer an inquiry on a queue; the reply's key.
    92 => fn msgq_reply / MsgqReply (queue: String, key: u32, reply: String) -> Result<u32, String>;
    /// Every message on a queue.
    93 => fn msgq_list / MsgqList (queue: String) -> Result<Vec<QMsg>, String>;
    /// Break messages waiting for the job: the queue, its break
    /// program (`*DSPMSG` for the system's) and the message.
    94 => fn breaks / Breaks () -> Vec<(String, (String, String), QMsg)>;
    /// The system reply list's answer to an inquiry: the reply and
    /// whether to dump the job, or `None` when no entry matches.
    95 => fn sysrpyl / Sysrpyl (msgid: String, data: Vec<u8>) -> Option<(String, bool)>;

    /// A subsystem that may be started: the library and the encoded
    /// description. `CPF1010` when it is active.
    100 => fn sbs_check / SbsCheck (name: String) -> Result<(String, Vec<u8>), String>;
    /// A monitor says its subsystem is starting: the encoded
    /// description.
    101 => fn sbs_register / SbsRegister (name: String, lib: String) -> Result<Vec<u8>, String>;
    /// What the calling monitor's subsystem is to do.
    102 => fn sbs_state / SbsState () -> SbsState;
    /// Every active subsystem.
    103 => fn sbs_list / SbsList () -> Vec<SbsInfo>;
    /// Every storage pool.
    104 => fn pools / Pools () -> Vec<PoolInfo>;
    /// `ENDSBS`.
    105 => fn sbs_end / SbsEnd (name: String, immediate: bool, delay: u32) -> Result<(), String>;
    /// A work management object's payload: `lib/name` of a type
    /// (`*JOBD`, `*CLS`, `*SBSD` ...).
    106 => fn wm_object / WmObject (qual: String, ty: String) -> Result<Vec<u8>, String>;
    /// A subsystem's private pool, defined by its monitor.
    107 => fn define_pool / DefinePool (name: String, size_kb: u64, actlvl: u32) -> ();
    /// `SBMJOB`: the job's number and the message saying where it went.
    108 => fn sbmjob / Sbmjob (req: SbmJob) -> Result<(u32, String), String>;
    /// The next job a monitor may start from a queue it holds: the
    /// priorities it may start (index 0-9) given its limits.
    109 => fn jobq_take / JobqTake (qual: String, allowed: Vec<bool>) -> Option<QJob>;
    /// The job is ending with this end code (0 normal, 20 and up
    /// abnormal); its completion message says so.
    110 => fn job_ending / JobEnding (code: u16) -> ();
    /// The job scheduler's tick: submit the schedule entries that are
    /// due; what was submitted.
    111 => fn scd_tick / ScdTick () -> Vec<String>;
    /// Entries the job logged since the last call, for the service's
    /// copy of its job log.
    112 => fn joblog_put / JoblogPut (entries: Vec<wm::joblog::Entry>) -> ();
    /// Open a spooled file for a printer file: its spool identifier.
    113 => fn splf_open / SplfOpen (attrs: SplfAttrs) -> Result<u32, String>;
    /// Append SCS data to an open spooled file, with its page and
    /// record counts so far.
    114 => fn splf_put / SplfPut (id: u32, data: Vec<u8>, pages: u32, records: u32) -> Result<(), String>;
    /// Close a spooled file, held when the printer file says `HOLD(*YES)`.
    115 => fn splf_close / SplfClose (id: u32, hold: bool) -> Result<(), String>;
    /// Open printer file `lib/file` from activation group `actgrp`, the
    /// job's overrides applied: the new spooled file and the attributes.
    116 => fn prt_open / PrtOpen (file: String, lib: String, actgrp: String) -> Result<(u32, Prtf), String>;
    /// The writer job `name`'s next step.
    117 => fn wtr_next / WtrNext (name: String) -> WtrStep;
    /// The writer printed spooled file `id`: its text and PDF.
    118 => fn wtr_printed / WtrPrinted (name: String, id: u32, text: String, pdf: Vec<u8>) -> Result<(), String>;
    /// `QSPLMAINT`'s cleanup: expired spooled files and captures of
    /// files long gone; what it did.
    119 => fn spool_maint / SpoolMaint () -> String;
    /// Where the last job of this name stands this IPL: 0 none yet, 1
    /// active or about to be, 2 ended.
    120 => fn job_state / JobState (name: String) -> u8;
    /// `QIPLSTS` for the next IPL, kept until then.
    121 => fn next_iplsts / NextIplsts (value: u8) -> Result<(), String>;
    /// `QWCRSSTS`: the receiver of a format, statistics reset when asked.
    122 => fn sys_status / SysStatus (format: String, reset: bool) -> Result<Vec<u8>, String>;

    /// Who the job is: its user, groups, special authorities, the
    /// owners it adopts.
    123 => fn whoami / Whoami () -> sec::auth::principal::Principal;
    /// The programs (`LIB/NAME`) whose owners the call stack adopts,
    /// nearest first; the service checks each is `USRPRF(*OWNER)`. The
    /// owners adopted.
    124 => fn adopt / Adopt (programs: Vec<String>) -> Result<Vec<String>, String>;
    /// Whether a user space is in the system domain.
    125 => fn us_domain / UsDomain (name: String, lib: String) -> bool;
    /// Sign on at display `device` (`console` for the system console):
    /// what to do next, or why not. `slic` sends it.
    126 => fn sign_on / SignOn (user: String, password: String, device: String, console: bool) -> Result<sec::signon::SignedOn, sec::signon::Refused>;
    /// Change the job's own password; `validated` says `QPWDVLDPGM`
    /// already accepted it in the job.
    127 => fn chg_pwd / ChgPwd (current: String, new: String, validated: bool) -> Result<(), String>;
    /// Service tools use `slic` saw (DST, the serial console): kind
    /// (`ST`, `DS`, `PW`), code, user; for the audit journal.
    128 => fn audit_lic / AuditLic (events: Vec<(String, String, String)>) -> ();
    /// `Provider::sec`: a security API's question, as the job.
    129 => fn sec_api / SecApi (q: sec::api::Query) -> Result<sec::api::Answer, ApiFail>;

    /// A `*CMD` by name, in `lib` or through the job's library list,
    /// with the authority to run it checked: its payload and the
    /// library it was found in; `None` when there is none; `Err` with
    /// the message identifier when it may not be used.
    130 => fn cmd_lookup / CmdLookup (name: String, lib: Option<String>) -> Result<Option<(Vec<u8>, String)>, String>;
    /// Run a system command's processing program in the service: the
    /// resolved command, its parameter block and which parameters the
    /// caller gave.
    131 => fn run_cmd / RunCmd (name: String, segments: Vec<Option<Vec<u8>>>, specified: Vec<bool>, typed: String) -> CmdReply;
    /// `run_cmd` from a job that makes the calls the command needs in
    /// its middle (`CmdReply::call`): `RUNSQL` and `RUNSQLSTM` statements
    /// that call procedures or fire triggers.
    1490 => fn run_cmd_calling / RunCmdCalling (name: String, segments: Vec<Option<Vec<u8>>>, specified: Vec<bool>, typed: String) -> CmdReply;

    /// A display device for a TN5250E session: the one named (made
    /// under `QAUTOCFG` when missing), else a free or new virtual
    /// display within `QAUTOVRT`. `Err` is the RFC 2877 response code.
    132 => fn device_allocate / DeviceAllocate (requested: String, devtype: String, model: String, kbdtype: String) -> Result<String, String>;
    /// A display's status: 1 varied on, 2 sign-on display, 3 active, 4
    /// recovery pending.
    133 => fn device_status / DeviceStatus (device: String, status: u8) -> Result<(), String>;
    /// `PWRDWNSYS` from a job that is not at the console: the service
    /// hands it to `slic`.
    134 => fn power_down / PowerDown (immediate: bool, delay: u32, restart: bool, iplsrc: u8) -> Result<(), String>;
    /// Sign on with an RFC 4777 substitute instead of a password.
    135 => fn sign_on_substitute / SignOnSubstitute (user: String, device: String, proof: sec::signon::Substitute) -> Result<sec::signon::SignedOn, sec::signon::Refused>;
    /// Open display file `lib/file` from activation group `actgrp`, the
    /// job's overrides applied: the file's payload and its real
    /// `lib/name`.
    136 => fn dsp_open / DspOpen (file: String, lib: String, actgrp: String) -> Result<(Vec<u8>, String), String>;
    /// A menu's attributes (encoded) and its real library.
    137 => fn menu_open / MenuOpen (name: String, lib: String) -> Result<(Vec<u8>, String), String>;
    /// A panel group's payload and its real library.
    138 => fn pnlgrp_open / PnlgrpOpen (name: String, lib: String) -> Result<(Vec<u8>, String), String>;
    /// Where writer `name` prints: the capture device, a LAN printer or
    /// a remote output queue.
    139 => fn wtr_target / WtrTarget (name: String) -> Result<WtrDest, String>;
    // --- panel data: work management (140-159)
    /// `WRKACTJOB`'s figures: the jobs and the machine's CPU since the
    /// display's last look, which moves to now when `advance`.
    140 => fn actjob_data / ActjobData (advance: bool) -> ActJobs;
    /// A job by `number/user/name` (blank for the caller): what
    /// `DSPJOB` and `WRKJOB` show.
    141 => fn job_detail / JobDetailReq (job: String) -> Result<JobDetail, String>;
    /// Spooled files, oldest first: of a user (blank for any) and a
    /// job (`number/user/name`, blank for any).
    142 => fn splf_list / SplfList (user: String, job: String) -> Vec<SplfAttrs>;
    /// The job queues subsystems hold: `lib/name` and the subsystem.
    143 => fn jobq_attach / JobqAttach () -> Vec<(String, String)>;
    /// The writers: name, device, status (`STR`, `WTR`, `HLD`, `END`,
    /// `JOBQ`), form type, output queue `lib/name`, files printed.
    144 => fn wtr_list / WtrList () -> Vec<(String, String, String, String, String, u32)>;
    /// Writer `name` could not print spooled file `id`: the message it
    /// sends (`msgid`, a line of text), and whether the file is held
    /// (the far end refused it) or waits to be tried again.
    145 => fn wtr_failed / WtrFailed (name: String, id: u32, msgid: String, text: String, hold: bool) -> Result<(), String>;
    /// Writer `name` could not finish spooled file `id` on its printer
    /// session: the file is ready again; `lost` when the session went
    /// away (a message), else the client refused it (an inquiry the
    /// writer waits on). `text` says why, `diag` is the client's
    /// diagnostic bytes in hex.
    146 => fn wtr_device_error / WtrDeviceError (name: String, id: u32, lost: bool, text: String, diag: String) -> Result<(), String>;
    /// The service's copy of active job `number`'s log, oldest first,
    /// for `DSPJOBLOG` of another job: its own user or `*JOBCTL`.
    147 => fn joblog_of / JoblogOf (number: u32) -> Result<Vec<wm::joblog::Entry>, String>;
    // --- panel data: messages and objects (160-179)
    /// What `DSPOBJD DETAIL(*FULL)` shows beyond `object`: `(field,
    /// value)` pairs (`CREATOR`, `SYSTEM`, `RELEASE`, `SIZE` in bytes,
    /// `DOMAIN`, `DAMAGED`, `PGP`, `AUDIT`, `LASTUSED`, `DAYSUSED`,
    /// `RESET`; dates `CYYMMDDHHMMSS`), `None` when not found.
    160 => fn obj_detail / ObjDetail (lib: String, name: String, ty: String) -> Option<Vec<(String, String)>>;
    /// The objects a name and type select in a library (or `*LIBL`),
    /// with their size in bytes: library, name, type, size.
    161 => fn obj_sizes / ObjSizes (lib: String, name: String, ty: String) -> Vec<(String, String, String, u64)>;
    /// The system reply list: sequence, message identifier, compare
    /// data, its start position, reply, dump.
    162 => fn rpyl_entries / RpylEntries () -> Result<Vec<RpyRow>, String>;
    /// The history log, oldest first: date (`CYYMMDD`), time
    /// (`HHMMSS`), message identifier, severity, type, job name, user,
    /// number and text, in that order.
    163 => fn hst_entries / HstEntries () -> Result<Vec<Vec<String>>, String>;
    /// A message file's descriptions: identifier and first-level text.
    164 => fn msgf_list / MsgfList (msgf: String, lib: String) -> Result<Vec<(String, String)>, String>;
    // --- panel data: system and security (180-199)
    /// A system value for `DSPSYSVAL`: its text, its type (`*SEC` ...)
    /// and the value's elements as shown.
    180 => fn sysval_panel / SysvalPanel (name: String) -> Option<(String, String, Vec<String>)>;
    /// Every system value for `WRKSYSVAL`: name, type and text.
    181 => fn sysval_panel_list / SysvalPanelList () -> Vec<(String, String, String)>;
    /// The network attributes for `DSPNETA`, by keyword.
    182 => fn neta_panel / NetaPanel () -> Result<Vec<(String, String)>, String>;
    /// `DSPUSRPRF TYPE(*BASIC)`: the panel's variables and values.
    183 => fn usrprf_panel / UsrprfPanel (name: String) -> Result<Vec<(String, String)>, String>;
    /// `WRKUSRPRF`: name, class and text of every profile.
    184 => fn usrprf_panel_list / UsrprfPanelList () -> Result<Vec<(String, String, String)>, String>;
    /// `DSPAUTUSR`: user, group, password change date, `X` for no
    /// password and text, by user or by group.
    185 => fn autusr_panel / AutusrPanel (by_group: bool) -> Result<Vec<Vec<String>>, String>;
    /// `DSPSFWRSC`: resource ID, option, feature, description, feature
    /// type, library and release of each installed product.
    186 => fn sfwrsc_panel / SfwrscPanel () -> Vec<Vec<String>>;
    /// `DSPAUTL`: the list's owner and text, then each user with its
    /// authority and `X` for list management.
    187 => fn autl_panel / AutlPanel (name: String) -> Result<Vec<Vec<String>>, String>;
    /// `WRKAUTL`: every authorization list and its text.
    188 => fn autl_panel_list / AutlPanelList () -> Result<Vec<(String, String)>, String>;
    /// `DSPSECAUD`: the audit journal, its receiver and the auditing
    /// system values, by label.
    189 => fn secaud_panel / SecaudPanel () -> Result<Vec<(String, String)>, String>;
    /// `WRKCFGSTS CFGTYPE(*DEV)`: name, status and text of each device.
    190 => fn cfgsts_panel / CfgstsPanel () -> Result<Vec<Vec<String>>, String>;
    /// `DSPDEVD`: the panel's variables and values.
    191 => fn devd_panel / DevdPanel (name: String) -> Result<Vec<(String, String)>, String>;
    // --- system displays (200-219)
    /// `CHGGRPA`: the caller becomes group job `name` (its group made
    /// when it has none) with `text`; `*NONE` leaves the group. The
    /// group's number.
    200 => fn grp_chg / GrpChg (name: String, text: String) -> Result<u32, String>;
    /// The caller's group: its number, the caller's group job name and
    /// every member (group job name, job number, text).
    201 => fn grp_info / GrpInfo () -> Option<GroupInfo>;
    /// A job the session started for `TFRGRPJOB` joins `group` as `name`.
    202 => fn grp_join / GrpJoin (group: u32, name: String, text: String, number: u32) -> Result<(), String>;
    /// A job left its group: it ended, or `ENDGRPJOB` ended it.
    203 => fn grp_leave / GrpLeave (number: u32) -> ();
    /// The caller's group data area (`*GDA`), 512 bytes.
    204 => fn gda_read / GdaRead () -> Result<Vec<u8>, String>;
    /// Change the caller's `*GDA` from `start` (1-based).
    205 => fn gda_write / GdaWrite (start: u32, bytes: Vec<u8>) -> Result<(), String>;
    /// The jobs at a display device, from the session holding it: job
    /// number, user, name and side (1 primary, 2 secondary), the job
    /// the display shows first.
    206 => fn ws_set / WsSet (device: String, jobs: Vec<WsJob>) -> ();
    /// The jobs at a display device as its session last said.
    207 => fn ws_get / WsGet (device: String) -> Vec<WsJob>;
    // --- registration facility (210-219)
    /// A registration facility question: the APIs', `ADDEXITPGM`'s,
    /// `WRKREGINF`'s, and a server's looking up or reporting on its
    /// exit programs.
    210 => fn regfac / Regfac (q: regfac::Query) -> Result<regfac::Answer, regfac::RegFail>;
    // --- UIM APIs (220-239)
    /// A search index's entries: title, root words, panel group
    /// (`LIB/NAME`) and help module of each topic.
    220 => fn schidx_entries / SchidxEntries (name: String, lib: String) -> Result<Vec<SchidxEntry>, String>;
    /// `CRTSCHIDX`: an empty search index.
    221 => fn schidx_create / SchidxCreate (name: String, lib: String, text: String, replace: bool) -> Result<String, String>;
    /// `ADDSCHIDXE`: a panel group's `:ISCH.` topics into a search index.
    222 => fn schidx_add / SchidxAdd (name: String, lib: String, pnlgrp: String, pnlgrp_lib: String) -> Result<String, String>;
    /// `RMVSCHIDXE`: a panel group's topics out of a search index.
    223 => fn schidx_remove / SchidxRemove (name: String, lib: String, pnlgrp: String) -> Result<String, String>;
    // --- panels batch 2: work, spool, journals (240-269)
    /// A batch 2 display's data (`work/qsjob/src/panels/work2.rs`):
    /// `what` names the display (`SBMJOB`, `SHRPOOL`, `SYSSTS`, ...),
    /// `args` its parameters; the header's variables and the list's
    /// entries as `(variable, value)` pairs of the display's panel group.
    240 => fn panel2_data / Panel2Data (what: String, args: Vec<String>) -> Result<PanelData, String>;
    // --- panels batch 2: programs, config, security, editors (270-299)
    /// A display of the second panel batch, `what` naming it (`PGM`,
    /// `SRVPGM`, `MODULE`, `BNDDIR`, `CMD`: library and name; `DEVD`;
    /// `HDWRSC`: the type; `UPRF`: the user and the display type): the
    /// panel's variables and its lists' entries.
    270 => fn sys2_panel / Sys2Panel (what: String, args: Vec<String>) -> Result<Sys2Data, String>;
    // --- SEU (300-319)
    /// SEU: a source member read whole and locked for the job, `*EXCL`
    /// to edit and `*SHRRD` to browse; a missing member opens empty to
    /// edit.
    300 => fn seu_open / SeuOpen (lib: String, file: String, member: String, edit: bool) -> Result<SrcMember, String>;
    /// SEU: write a member's records (sequence, date, data) back, the
    /// member added when new, its source type and text set.
    301 => fn seu_save / SeuSave (lib: String, file: String, member: String, records: Vec<(u32, u32, String)>, srctype: String, text: String) -> Result<(), String>;
    /// SEU: release the member `seu_open` locked.
    302 => fn seu_close / SeuClose (lib: String, file: String, member: String) -> ();
    // --- PDM (320-339)
    /// PDM: a source member's lines; `None` when the file or member is
    /// missing.
    320 => fn pdm_read / PdmRead (lib: String, file: String, member: String) -> Result<Option<Vec<String>>, String>;
    /// PDM: a source member's lines replaced, file and member made when
    /// missing.
    321 => fn pdm_write / PdmWrite (lib: String, file: String, member: String, lines: Vec<String>, srctype: String) -> Result<(), String>;
    /// PDM: a user-defined options member (the shared `QGPL/QAUOOPT` as
    /// the system reads it).
    322 => fn pdm_options / PdmOptions (lib: String, file: String, member: String) -> Result<Option<Vec<String>>, String>;
    /// PDM: a user-defined options member written.
    323 => fn pdm_options_put / PdmOptionsPut (lib: String, file: String, member: String, lines: Vec<String>) -> Result<(), String>;
    /// PDM: the job's user's session defaults, blank when none.
    324 => fn pdm_defaults / PdmDefaults () -> String;
    /// PDM: the job's user's session defaults stored.
    325 => fn pdm_defaults_put / PdmDefaultsPut (text: String) -> Result<(), String>;
    // --- SDA (340-359)
    // --- DFU and RLU (360-379)
    /// DFU: each record format's key fields, in key order.
    360 => fn dfu_keys / DfuKeys (lib: String, file: String) -> Result<Vec<(String, Vec<String>)>, String>;
    /// DFU: a DFU program's real library and definition; `None` when
    /// there is none.
    361 => fn dfu_pgm / DfuPgm (lib: String, name: String) -> Result<Option<(String, String)>, String>;
    /// DFU: a DFU program created (or a DFU program of the name
    /// replaced); its real library.
    362 => fn dfu_pgm_put / DfuPgmPut (lib: String, name: String, def: String, text: String) -> Result<String, String>;
    /// DFU: a DFU program deleted.
    363 => fn dfu_pgm_delete / DfuPgmDelete (lib: String, name: String) -> Result<(), String>;
    // --- STRDBG screens (380-399)
    /// The debugger: a program's modules with their source and
    /// statement lines, for Display Module Source.
    380 => fn dbg_program / DbgProgramReq (lib: String, name: String) -> Result<DbgProgram, String>;
    /// `STRSRVJOB`: this job services the job named `number/user/name`.
    381 => fn srvjob_start / SrvJobStart (job: String) -> Result<String, String>;
    /// `ENDSRVJOB`: the serviced job is let go; its name.
    382 => fn srvjob_end / SrvJobEnd () -> Result<String, String>;
    /// The job this one services, `number/user/name`; empty for none.
    383 => fn srvjob_serving / SrvJobServing () -> String;
    /// The servicing job: an order for the serviced job.
    384 => fn srvjob_order / SrvJobOrder (order: DbgOrder) -> Result<(), String>;
    /// The serviced job: the orders waiting for it.
    385 => fn srvjob_orders / SrvJobOrders () -> Vec<DbgOrder>;
    /// The serviced job: news for the job servicing it.
    386 => fn srvjob_event / SrvJobEvent (event: DbgEvent) -> Result<(), String>;
    /// The servicing job: the news waiting for it.
    387 => fn srvjob_events / SrvJobEvents () -> Vec<DbgEvent>;
    /// A service entry point (QAP `Debug`): the next call of program
    /// `lib/name` by a job of `user` (`*CURRENT` the job's) attaches
    /// that job to this one as `STRSRVJOB` would; the program resolved.
    388 => fn srvent_set / SrvEntSet (lib: String, name: String, user: String) -> Result<String, String>;
    /// This job's service entry point for `lib/name` removed; `*ALL`
    /// removes them all.
    389 => fn srvent_remove / SrvEntRemove (lib: String, name: String) -> Result<(), String>;
    /// The programs, `LIB/NAME`, with service entry points for this
    /// job's user.
    390 => fn srvent_list / SrvEntList () -> Vec<String>;
    /// This job is about to call `lib/name`: an entry point for it and
    /// the job's user attaches the job to the entry's owner; the
    /// program, `LIB/NAME`, when it did, else empty.
    391 => fn srvent_hit / SrvEntHit (lib: String, name: String) -> String;
    // --- STRSQL (400-419)
    /// STRSQL: the job's SQL session started with its naming (`*SYS`,
    /// `*SQL`) and commitment control (`*NONE`, `*CHG`, `*CS`,
    /// `*ALL`); whether it started a definition (one already active is
    /// kept and left alone).
    400 => fn isql_start / IsqlStart (naming: String, commit: String) -> Result<bool, String>;
    /// STRSQL: one statement run (or with `check` only parsed), at most
    /// `max_rows` rows of a query returned.
    401 => fn isql_run / IsqlRun (text: String, naming: String, check: bool, max_rows: u32) -> IsqlReply;
    /// STRSQL: the session ended, pending changes committed or rolled
    /// back; how many there were.
    402 => fn isql_end / IsqlEnd (commit: bool) -> Result<u64, String>;
    /// STRSQL: the job's user's saved session (`QUSRSYS/QSQLSESS`).
    403 => fn isql_session / IsqlSession () -> Option<String>;
    /// STRSQL: the job's user's session saved, or with `None` dropped.
    404 => fn isql_session_put / IsqlSessionPut (text: Option<String>) -> Result<(), String>;
    // --- STRSST (420-439)
    /// SST: sign a service tools user on for this job (the job's user
    /// needs `*SERVICE`): the privileges, or why not.
    420 => fn sst_sign_on / SstSignOn (user: String, password: String) -> Result<svctools::Privilege, svctools::users::SignOnError>;
    /// SST: change an expired password, signing the user on.
    421 => fn sst_change_password / SstChangePassword (user: String, old: String, new: String) -> Result<svctools::Privilege, String>;
    /// SST: the job's service tools user signs off.
    422 => fn sst_sign_off / SstSignOff () -> ();
    /// SST: the configured units and the disks in no ASP.
    423 => fn sst_disks / SstDisks () -> Result<(Vec<svctools::env::DiskUnit>, Vec<svctools::env::NonConfigured>), String>;
    /// SST: a disk change as DST makes it (`add`, `remove`, `mirror`,
    /// `unmirror`, `suspend`, `resume`, `replace`, `threshold` with the
    /// percent as `unit`); the unit number a new unit got.
    424 => fn sst_disk_change / SstDiskChange (op: String, unit: u16, device: String) -> Result<u16, String>;
    /// SST: the ASP threshold and the parity-capable controllers.
    425 => fn sst_disk_facts / SstDiskFacts () -> Result<(u8, Vec<String>), String>;
    /// SST: the product activity log and the LIC log's lines.
    426 => fn sst_logs / SstLogs () -> Result<(Vec<svctools::env::LogEntry>, Vec<String>), String>;
    /// SST: the hardware resource table and the processor count.
    427 => fn sst_resources / SstResources () -> Result<(Vec<svctools::env::ResourceRow>, u32), String>;
    /// SST: a page of a unit (from 0), or an object header by ID.
    428 => fn sst_storage / SstStorage (unit: u16, page: u64, id: String) -> Result<Vec<u8>, String>;
    /// SST: the security flags as their byte.
    429 => fn sst_security / SstSecurity () -> Result<u8, String>;
    /// SST: the security flags changed.
    430 => fn sst_set_security / SstSetSecurity (flags: u8) -> Result<(), String>;
    /// SST: the user IDs without their password hashes, as the LIC
    /// record encodes them.
    431 => fn sst_users / SstUsers () -> Result<Vec<u8>, String>;
    /// SST: a change to the user IDs (`create`, `delete`, `enable`,
    /// `disable`, `privileges`, `reset`); the message of a refusal.
    432 => fn sst_user_change / SstUserChange (op: String, name: String, password: String, text: String, privileges: svctools::Privilege) -> Result<(), String>;
    /// SST: the units of the device parity sets.
    433 => fn sst_parity / SstParity () -> Result<Vec<svctools::env::ParityUnit>, String>;
    /// SST: a device parity change as DST makes it: `start` (`level` 5
    /// or 6 over `units`), `stop` (`set`), `include` (`units[0]` in
    /// `set`), `exclude` (`units[0]`); the line the message line shows.
    434 => fn sst_parity_change / SstParityChange (op: String, level: u8, set: u8, units: Vec<u16>) -> Result<String, String>;
    /// SST: remove a hardware resource that does not report.
    435 => fn sst_remove_resource / SstRemoveResource (name: String) -> Result<(), String>;
    // --- the integrated file system (440-459)
    /// One IFS operation for the job (`crate::ifs`): descriptors,
    /// directory streams and locks are the connection's and end with it.
    440 => fn ifs / IfsReq (op: crate::ifs::IfsOp) -> crate::ifs::IfsReply;

    // --- host servers (720-739; net/hostserver, stgsvc/hostsvr.rs)
    /// Prove `user` to a host server with a password substitute over
    /// the connection's seeds, or a profile token when `token` is not
    /// empty: checked as a sign-on (`QMAXSIGN`, audit). With `swap` the
    /// job then runs as the user (`QSYGETPH` and `QWTSETP`).
    720 => fn host_signon / HostSignon (user: String, proof: sec::signon::Substitute, token: Vec<u8>, swap: bool) -> Result<HostSignedOn, HostRefused>;
    /// A profile token for `user` proved as `host_signon` proves it:
    /// `kind` single use (`0xF1`), multiple use (`0xF2`) or regenerable
    /// (`0xF3`), good for `timeout` seconds.
    721 => fn host_token / HostToken (user: String, proof: sec::signon::Substitute, token: Vec<u8>, kind: u8, timeout: u32) -> Result<Vec<u8>, HostRefused>;
    /// Change `user`'s password: the old one proved by the substitute,
    /// the new one protected with the old one's token (`new_len` bytes
    /// for the SHA forms), the old one with the new one's (`old_len`).
    722 => fn host_chgpwd / HostChgPwd (user: String, proof: sec::signon::Substitute, new_protected: Vec<u8>, new_len: u32, old_protected: Vec<u8>, old_len: u32) -> Result<(), HostRefused>;
    /// The job runs as its own user again (a prestart job between
    /// connections).
    723 => fn host_reset / HostReset () -> ();

    // --- QAP sessions (739-749; docs/QAP.md, stgsvc/qap.rs). Only a
    // QAP connection job (QAPCNN) may ask.
    /// Whether another connection job ended this job's session since
    /// it last asked: `Some(true)` an operator, `Some(false)` a sign-off.
    739 => fn qap_ended / QapEnded () -> Option<bool>;
    /// Sign on as a 5250 display would (`QMAXSIGN`, audit), with no
    /// device; on success the job runs as the user and a session is
    /// made. An expired password signs nothing on.
    740 => fn qap_signon / QapSignon (user: String, password: String) -> Result<QapSession, QapRefused>;
    /// Change `user`'s password, the old one checked as a sign-on; on
    /// success, signed on as `qap_signon`. In a signed-on job, only for
    /// the job's own user.
    741 => fn qap_chgpwd / QapChgPwd (user: String, old: String, new: String) -> Result<QapSession, QapRefused>;
    /// Move the session `token` names to this job; the job runs as its
    /// user.
    742 => fn qap_resume / QapResume (token: Vec<u8>) -> Result<QapSession, QapRefused>;
    /// End the session, `operator` when an operator ended this job; the
    /// job runs as its own user again and the session's other jobs are
    /// told (`qap_ended`).
    743 => fn qap_signoff / QapSignoff (token: Vec<u8>, operator: bool) -> ();
    /// This job's connection closed: the session waits to be resumed.
    744 => fn qap_detach / QapDetach (token: Vec<u8>) -> ();
    /// End every session (the QAP server ended).
    745 => fn qap_end_all / QapEndAll () -> ();
    /// When the job's user's password expires (milliseconds since 1970,
    /// `None` when it does not), and `QPWDEXPWRN`.
    746 => fn qap_pwd_status / QapPwdStatus () -> (Option<i64>, u16);
    /// A Telnet ticket for the job's signed-on user: 32 bytes, and the
    /// seconds it lives.
    747 => fn qap_ticket / QapTicket () -> Result<(Vec<u8>, u32), QapRefused>;
    /// The Telnet server redeems a ticket for `user` at `device`; `tls`
    /// says how the client connected. The ticket is used up whatever
    /// the answer; on success the sign-on checks follow, all but the
    /// password. Only `QTVTELNET` may ask.
    748 => fn telnet_ticket / TelnetTicket (user: String, ticket: Vec<u8>, device: String, tls: bool) -> Result<sec::signon::SignedOn, sec::signon::Refused>;
    /// Attach this job to the session `token` names beside its other
    /// connection jobs (QAP version 4); the job runs as its user with
    /// its own library list.
    749 => fn qap_attach / QapAttach (token: Vec<u8>) -> Result<QapSession, QapRefused>;

    // --- QAP spool (750-759; docs/QAP.md, stgsvc/qap/spool.rs). Only a
    // QAP connection job asks; each is checked and audited as the
    // spooled-file command it stands for, as the job's user.
    /// `ListSpooledFiles`, as `WRKSPLF` and `WRKOUTQ` list.
    750 => fn qap_splf_list / QapSplfList (req: ListSpooledFiles) -> Result<SpooledFiles, QapRefused>;
    /// `ReadSpooledFile`, as `DSPSPLF` reads.
    751 => fn qap_splf_read / QapSplfRead (req: ReadSpooledFile) -> Result<SpooledData, QapRefused>;
    /// `HoldSpooledFile`, as `HLDSPLF`.
    752 => fn qap_splf_hold / QapSplfHold (id: SpooledFileId, immediately: bool) -> Result<(), QapRefused>;
    /// `ReleaseSpooledFile`, as `RLSSPLF`.
    753 => fn qap_splf_release / QapSplfRelease (id: SpooledFileId) -> Result<(), QapRefused>;
    /// `DeleteSpooledFile`, as `DLTSPLF`.
    754 => fn qap_splf_delete / QapSplfDelete (id: SpooledFileId) -> Result<(), QapRefused>;
    /// `MoveSpooledFile`, as `CHGSPLFA OUTQ`; `first` to the top.
    755 => fn qap_splf_move / QapSplfMove (id: SpooledFileId, outq: ObjectName, first: bool) -> Result<(), QapRefused>;
    /// `ListOutputQueues`, as `WRKOUTQ` lists.
    756 => fn qap_outq_list / QapOutqList (req: ListOutputQueues) -> Result<OutputQueues, QapRefused>;

    // --- Telnet sign-on before the device (757-759; work/qsjob/src/work/telnet.rs)
    /// Whether `proof` is `user`'s password, nothing changed: what the
    /// `INIT0100` exit program is told. Only the Telnet server's jobs
    /// (`QTVTELNET`, `QTVDEVICE`) may ask.
    757 => fn telnet_verify / TelnetVerify (user: String, proof: sec::signon::Substitute) -> bool;
    /// An `INIT0100` exit program allowed automatic sign-on as `user`:
    /// every sign-on check but the password. Only the Telnet server's jobs may ask.
    758 => fn telnet_exit_signon / TelnetExitSignon (user: String, device: String) -> Result<sec::signon::SignedOn, sec::signon::Refused>;

    // --- QAP messages (760-769; docs/QAP.md, stgsvc/qap/messages.rs).
    // Only a QAP connection job asks; each is checked as the message
    // command it stands for, as the job's user. Messages come as the
    // queue keeps them; the job puts their text in its language.
    /// `ListMessages`, as `DSPMSG`: the count, and the page in arrival
    /// order (newest first when asked).
    760 => fn qap_msg_list / QapMsgList (queue: Queue, newest_first: bool, start: u32, max: u32) -> Result<(u32, Vec<QMsg>), QapRefused>;
    /// `ReplyMessage`, as `SNDRPYMSG`.
    761 => fn qap_msg_reply / QapMsgReply (queue: Queue, key: u32, reply: String) -> Result<(), QapRefused>;
    /// `RemoveMessages`, as `RMVMSG`: all or none.
    762 => fn qap_msg_remove / QapMsgRemove (queue: Queue, keys: Vec<u32>) -> Result<(), QapRefused>;
    /// `SendMessage`, as `SNDMSG`; an inquiry's reply comes to the
    /// user's own queue: the key it will answer.
    763 => fn qap_msg_send / QapMsgSend (to: Recipient, text: String, inquiry: bool) -> Result<Option<u32>, QapRefused>;
    // --- QAP management (770-779; docs/QAP.md, stgsvc/qap/manage.rs).
    // Only a QAP connection job asks, for what it cannot read through
    // the commands' own requests; as the job's user.
    /// `ListPtfs`, as `DSPPTF` reads the PTF database: by product, then
    /// identifier.
    770 => fn qap_mgmt_ptfs / QapMgmtPtfs (product: String) -> Result<Vec<Ptf>, QapRefused>;
    /// `ListDiskUnits`: the disk configuration and the ASPs.
    771 => fn qap_mgmt_disks / QapMgmtDisks () -> Result<DiskUnits, QapRefused>;
    /// `IplStatus`: the LIC record's last IPL and the next slot.
    772 => fn qap_mgmt_ipl / QapMgmtIpl () -> Result<IplStatus, QapRefused>;
    /// `PowerDown`, checked as `PWRDWNSYS` (`*JOBCTL`), then handed to `slic`.
    773 => fn qap_mgmt_power / QapMgmtPower (req: PowerDown) -> Result<(), QapRefused>;
    // --- QAP development (780-789; docs/QAP.md version 8,
    // stgsvc/qap/develop.rs). Only a QAP connection job asks, as its
    // user; the member's locks are the job's.
    /// `ReadMember`, as `STRSEU` reads: the records in UTF-8; with
    /// `lock`, the member held `*SHRNUP` by the job.
    780 => fn qap_dev_read / QapDevRead (member: MemberName, lock: bool) -> Result<MemberData, QapRefused>;
    /// `WriteMember`: the records dated (`qapd::develop::dated`),
    /// converted to the file's CCSID and written whole; the job's lock
    /// on the member ends. The member's records.
    781 => fn qap_dev_write / QapDevWrite (member: MemberName, records: Vec<SourceRecord>, renumber: bool, srctype: Option<String>, text: Option<String>) -> Result<u32, QapRefused>;
    /// `UnlockMember`: the job's `*SHRNUP` lock on the member ends.
    782 => fn qap_dev_unlock / QapDevUnlock (member: MemberName) -> Result<(), QapRefused>;

    // --- communications objects (1180-1189; net/cmncfg, stgsvc/cmn.rs)
    /// A communications display's data: `LIND` (`WRKLIND`; args the
    /// name or generic name), `DSPLIND` (args the line), `CFGSTS`
    /// (`WRKCFGSTS`; args type, description, range, status filter).
    1180 => fn cmn_panel / CmnPanel (what: String, args: Vec<String>) -> Result<Sys2Data, String>;
    /// A line's, controller's or device's status for `RTVCFGSTS`
    /// (`ty` `*LIN`, `*CTL`, `*DEV`): its code and text, `None` when
    /// there is no such object.
    1181 => fn cfg_status / CfgStatus (name: String, ty: String) -> Option<(u16, String)>;
    // --- the small servers and their clients (1200-1209; SNDTCPSPLF, LPR)
    /// The spooled file `file` of `job` (`*` for the caller's,
    /// `number/user/name` otherwise) numbered `splnbr` (`*ONLY`,
    /// `*LAST`, a number), read as `DSPSPLF` reads it: its attributes
    /// and data.
    1200 => fn splf_fetch / SplfFetch (file: String, job: String, splnbr: String) -> Result<(SplfAttrs, Vec<u8>), String>;
    /// The user and password `ADDSMTPLE TYPE(*HOSTAUTH)` keeps for the
    /// mail router `host` (`FWDHUBSVR`, else `MAILROUTER`): only for the
    /// router `CHGSMTPA` names, unsealed with the LIC partition's key.
    1201 => fn smtp_relay_auth / SmtpRelayAuth (host: String) -> Option<(String, String)>;

    // --- certificates (1240-1249; net/certs admin, stgsvc/certs.rs)
    /// An application ID's certificate and trust from the `*SYSTEM`
    /// store, which only the service opens (its stash key is the LIC
    /// partition's). An empty ID asks for the trusted CAs alone (any
    /// job); a certificate goes only to the system's server profiles
    /// or a user with `*ALLOBJ` and `*IOSYSCFG`.
    1240 => fn cert_app / CertApp (app_id: String) -> Result<CertTrust, String>;
    /// A certificate display's data: `CRT` (`QSWRKCRT`; args the store
    /// and its password), `DSPCRT` (store, password, label), `APPID`
    /// (`QSWRKAPPID`).
    1241 => fn cert_panel / CertPanel (what: String, args: Vec<String>) -> Result<Sys2Data, String>;
    /// The expiry scan: warnings go to `QSYSOPR`; the lines for the log.
    1242 => fn cert_expiry / CertExpiry () -> Vec<String>;
    /// The system's own TLS certificate and key (PEM), which a server
    /// presents when none is assigned to it; `made` is stored when there
    /// is none yet. Only the system's server profiles, or a user with
    /// `*ALLOBJ` and `*IOSYSCFG`.
    1243 => fn system_identity / SystemIdentity (made: Option<(String, String)>) -> Result<Option<(String, String)>, String>;
    // --- the update service (1250; lic/slic/src/cpp/updcmd.rs)
    /// The hourly look at the update check schedule (`QSCHGUPDA`): the
    /// check runs when it is due; the lines for the log.
    1250 => fn upd_tick / UpdTick () -> Vec<String>;
    // --- HTTP Server Administration (1260-1269; stgsvc/webadm.rs)
    /// An audit entry for a web user of the administration server:
    /// `kind` `PW` (`a` the reason code), `AF` (`a` the object
    /// `LIB/NAME`, `b` what was missing) or `ZC` (`a` the object, `b`
    /// what changed). Only a job running as `QTMHHTTP` may send it.
    1260 => fn web_audit / WebAudit (kind: String, user: String, a: String, b: String) -> ();
    /// A certificate call of the administration server
    /// (`httpadmin::certmgr::wire`: a `CertCall`, the answer a
    /// `CertReply`). One that changes stores needs `*ALLOBJ` and
    /// `*SECADM` of the job's user (the server sends it as the web
    /// user); one that reads, the server's own user or those. It
    /// carries store passwords: never logged.
    1261 => fn web_certs / WebCerts (call: Vec<u8>) -> Vec<u8>;
    /// The job's own log as the service keeps it, every entry, one
    /// line each as `DSPJOBLOG` shows them.
    1262 => fn web_joblog / WebJoblog () -> Vec<String>;
    /// Access for Web's stores (`QUSRSYS/QZXWPOL`, `QZXWPRF`;
    /// stgsvc/afwstore.rs): `who`'s entries (key, value), replaced by
    /// `put` first when it is given. Only job `ACCESSWEB` running as
    /// `QTMHHTTP` may send it; the stores are `*PUBLIC *USE`.
    1263 => fn web_store / WebStore (index: String, who: String, put: Option<Vec<(String, String)>>) -> Result<Vec<(String, String)>, String>;
    // --- TCP/IP (690; crate::tcp)
    /// TCP/IP configuration and operation: one operation and its answer.
    690 => fn tcp / Tcp (op: crate::tcp::TcpOp) -> crate::tcp::TcpReply;
    // --- QSH and environment variables (1300; crate::qsh, stgsvc/qsh.rs)
    /// System-level environment variables and the profiles' IDs.
    1300 => fn qsh / QshReq (op: crate::qsh::QshOp) -> crate::qsh::QshReply;
    // --- licensed programs (1320-1329; licpgm, cpp/lpcmd.rs)
    /// A licensed program display's rows: `INSTALLED` (GO LICPGM 10:
    /// product, option, status, text, release), `SFWRSC`, `LICINF`
    /// (args the product or none), `AGREEMENTS` (product, release, text,
    /// status), `AGRTEXT` (args product and release: the text, one row
    /// per line), `ACCEPT` and `DECLINE` (args product and release),
    /// `MEDIA` (args the save file `LIB/NAME`: product, option, type,
    /// load ID, release, text of each load in it).
    1320 => fn licpgm_panel / LicpgmPanel (what: String, args: Vec<String>) -> Result<Vec<Vec<String>>, String>;
    /// A product or license API (`QSZRTVPR`, `QSZCRTPD`, ... `QLZAREQ`)
    /// over its parameters' bytes: the receiver bytes, or the message
    /// ID and its data for the error code parameter.
    1321 => fn licpgm_api / LicpgmApi (api: String, parms: Vec<Vec<u8>>) -> Result<Vec<u8>, (String, Vec<u8>)>;
    // --- service: problems, dumps, traces, SST (1400-1419)
    /// A service action (`docs/SERVICE.md`, `lic/slic/src/stgsvc/svcop.rs`):
    /// `op` names it (`prb-analyze`, `prb-report`, `dump-system`,
    /// `trace-point`, `sst-capacity`, ...), `args` its operands; the
    /// answer's lines.
    1400 => fn service_op / ServiceOp (op: String, args: Vec<String>) -> Result<Vec<String>, String>;
    // --- hardware resources (1420-1429)
    /// The hardware resource table, from the hardware resource service
    /// (`lic/hwrsrc`, `lic/slic/src/hwsvc/`); with `refresh`, the ports'
    /// link state read again.
    1420 => fn hw_table / HwTable (refresh: bool) -> Result<hwrsrc::Table, String>;
    /// The configuration descriptions that name resource `name`:
    /// `(description, *LIND|*DEVD|*CTLD)`.
    1421 => fn hw_cfgds / HwCfgds (name: String) -> Vec<(String, String)>;
    /// The machine's identity: `QSRLNBR`, `QMODEL` and what the firmware
    /// reports (`hwrsrc::dmi`).
    1422 => fn machine / Machine () -> MachineInfo;
    // --- DDM and DRDA (1460-1469; net/ddm, stgsvc/ddm.rs)
    /// Prove `user` to the DDM server with the password itself (the
    /// DRDA mechanisms that carry it): checked as a sign-on; with `swap`
    /// the job then runs as the user.
    1460 => fn ddm_signon / DdmSignon (user: String, password: String, swap: bool) -> Result<HostSignedOn, HostRefused>;
    /// Store the DDM file `lib/name` (a `*FILE` of attribute `DDMF`)
    /// with `payload`, `ddm::objects::DdmFile`'s text: `create` makes it
    /// (`replace` deletes one there first), else it must exist. The
    /// library it is in.
    1461 => fn ddmf_put / DdmfPut (lib: String, name: String, payload: String, text: String, create: bool, replace: bool) -> Result<String, String>;
    /// The DDM file `lib/name` (`*LIBL` searched): its library and
    /// payload text.
    1462 => fn ddmf_get / DdmfGet (lib: String, name: String) -> Result<(String, String), String>;
    /// `ADDSVRAUTE`, `CHGSVRAUTE` (`op` `ADD`, `CHG`) of `user`'s entry
    /// for `server`: the remote user ID and password (`None` keeps it);
    /// `RMV` removes it. The completion text.
    1463 => fn svraute / SvrAutE (op: String, user: String, server: String, usrid: Option<String>, password: Option<String>) -> Result<String, String>;
    /// The job user's server authentication entry for `server`: the
    /// remote user ID and password (empty when none is kept).
    1464 => fn svraute_get / SvrAutEGet (server: String) -> Option<(String, String)>;
    /// The jobs of a display session that are to end, of those named:
    /// `ENDJOB`'s and their subsystem's end, and whether `*IMMED`.
    1440 => fn ws_end_requests / WsEndRequests (jobs: Vec<u32>) -> Vec<(u32, bool)>;
    /// The job's accounting code (`RTVJOBA ACGCDE`); blank for none.
    1470 => fn acgcde / Acgcde () -> String;
    // --- SQL CLI server mode (1480-1489; stgsvc/sqlsrv.rs)
    /// A ticket for a `QSQSRVR` job to serve one of this job's CLI
    /// connections as its user.
    1480 => fn sqlsrv_ticket / SqlsrvTicket () -> Vec<u8>;
    /// A `QSQSRVR` prestart job takes a ticket's connection: it runs as
    /// the client's user, or as `user` (the password checked as a
    /// sign-on). The client's qualified name.
    1481 => fn sqlsrv_assume / SqlsrvAssume (ticket: Vec<u8>, user: String, password: String) -> Result<String, HostRefused>;
    /// The connection ended: the job's SQL goes, its own user again.
    1482 => fn sqlsrv_end / SqlsrvEnd () -> ();
    // --- database statistics (1495; sql::collect_statistics)
    /// `QDBFSTCCOL`'s pass: the column statistics asked for and those
    /// gone stale collected; the lines for the log.
    1495 => fn stats_tick / StatsTick () -> Vec<String>;
    // --- the system arbiter's watch (1496; storage thresholds, power)
    /// `QSYSARB5`'s pass: the system ASP against its threshold and
    /// `QSTGLOWLMT`, the power supply, the batch restricted state's
    /// time; the commands the job is to run as `QSYS`.
    1496 => fn arb_tick / ArbTick () -> Vec<String>;
    // --- NetServer security (1500-1504; sec::netsvr, stgsvc/nslogon.rs)
    /// A `QZLSFILE` job signs a client on: its `NTLMv2` response checked
    /// against the profile's NT hash, which stays in the service. An
    /// unknown user is `logon.guest` when that profile is usable. The
    /// profile and the session base key; with `swap` the job then runs
    /// as it. A failure counts toward `QMAXSIGN` for `NetServer` only.
    1500 => fn netsvr_signon / NetsvrSignon (logon: sec::netsvr::Logon, swap: bool) -> Result<sec::netsvr::LoggedOn, sec::netsvr::Refusal>;
    /// `QZLSSERVER` started: every user enabled for `NetServer` again,
    /// `QMAXSIGN` taken now.
    1501 => fn netsvr_started / NetsvrStarted () -> ();
    /// Enable `user` for `NetServer` again (`QZLSCHSI`): `*IOSYSCFG`.
    /// Whether it was disabled.
    1502 => fn netsvr_enable_user / NetsvrEnableUser (user: String) -> Result<bool, String>;
    /// The users disabled for `NetServer`, by name, with when.
    1503 => fn netsvr_disabled_users / NetsvrDisabledUsers () -> Vec<(String, u64)>;
    /// Open a spooled file for a `NetServer` print document: a file of
    /// the signed-on profile's `QPRTJOB` (the job's current profile, a
    /// guest's too; never one the client names), on `attrs.outq`. Only a
    /// `QZLSFILE` job running as a profile asks.
    1504 => fn netsvr_splf_open / NetsvrSplfOpen (attrs: SplfAttrs) -> Result<u32, String>;
    // --- NetServer (1510-1519; crate::netsvr, stgsvc/netsvr.rs)
    /// A `QZLS*` API over its parameters' bytes (`netsvrcfg::api`): the
    /// answer's bytes, or the message ID and its data for the error
    /// code parameter.
    1510 => fn netsvr_api / NetsvrApi (api: String, parms: Vec<Vec<u8>>) -> Result<Vec<u8>, (String, Vec<u8>)>;
    /// The session table and the configuration files for the
    /// `QZLSSERVER` and `QZLSFILE` jobs.
    1511 => fn netsvr / Netsvr (op: crate::netsvr::NsOp) -> crate::netsvr::NsReply;
    // --- NFS (1540-1559; crate::nfs, stgsvc/nfs/)
    /// The export table, the daemon registry and the NFS options: one
    /// request and its answer (docs/NFS.md sections 4 and 6).
    1540 => fn nfs / Nfs (op: crate::nfs::NfsOp) -> crate::nfs::NfsReply;
    /// `QZNFRTVE` or `QZNFNFSO` over its parameters' bytes: the answer's
    /// bytes, or the message ID and its data for the error code.
    1541 => fn nfs_api / NfsApi (api: String, parms: Vec<Vec<u8>>) -> Result<Vec<u8>, (String, Vec<u8>)>;
    // --- the directory server (1560-1567; crate::dir, stgsvc/dirsrv/)
    /// A connection to instance `instance` opened: its session and the
    /// instance's settings. Only the instance's job (`QDIRSRV`, named
    /// after it) asks; the first open of an instance makes its store.
    1560 => fn dir_open / DirOpen (instance: String, conn: crate::dir::DirConn) -> Result<crate::dir::DirOpened, crate::dir::DirError>;
    /// A bind request's BER bytes with the connection's facts now; the
    /// session is bound as the answer says.
    1561 => fn dir_bind / DirBind (session: u64, msg: Vec<u8>, conn: crate::dir::DirConn) -> Result<crate::dir::DirAnswer, crate::dir::DirError>;
    /// An add, modify, delete, modify DN, compare or extended request:
    /// one store transaction.
    1562 => fn dir_op / DirOp (session: u64, msg: Vec<u8>) -> Result<crate::dir::DirAnswer, crate::dir::DirError>;
    /// A search request (or the next page of a paged one): its first
    /// entries within `budget`.
    1563 => fn dir_search / DirSearch (session: u64, msg: Vec<u8>, budget: crate::dir::DirBudget) -> Result<crate::dir::DirAnswer, crate::dir::DirError>;
    /// The next entries of `cursor` within `budget`.
    1564 => fn dir_next / DirNext (session: u64, cursor: u64, budget: crate::dir::DirBudget) -> Result<crate::dir::DirAnswer, crate::dir::DirError>;
    /// A search abandoned, or the connection ended.
    1565 => fn dir_close / DirClose (session: u64, what: crate::dir::DirClose) -> Result<(), crate::dir::DirError>;
    /// The job's connection counts, for `cn=monitor`.
    1566 => fn dir_conns / DirConns (instance: String, counts: crate::dir::DirConns) -> Result<(), crate::dir::DirError>;
    /// What the session's persistent searches saw since the last ask,
    /// at most `max` entries; answered at once (the job polls).
    1567 => fn dir_changes / DirChanges (session: u64, max: u32) -> Result<crate::dir::DirChanges, crate::dir::DirError>;
    /// The directory server's administration (`dirsrv::admin::DirAdmin`)
    /// as the job's current user: Navigator's and QAP's questions.
    1568 => fn dir_admin / DirAdmin (op: crate::diradmin::DirAdminOp) -> crate::diradmin::DirAdminReply;
    // --- directory publishing (1570-1572; crate::dirpub, stgsvc/dirsrv/publish.rs)
    /// `publish.conf` for `QGLDPUBE` and `QGLDPUBA`, the agents'
    /// passwords unsealed: only to jobs running as `QDIRSRV`.
    1570 => fn dirpub_config / DirpubConfig () -> Result<crate::dirpub::PubConfig, String>;
    /// Agent `agent`'s changes after `since`, or a resync; `status` is
    /// the agent's, kept for Navigator and QAP.
    1571 => fn dirpub_events / DirpubEvents (agent: String, since: crate::dirpub::PubCursor, status: crate::dirpub::PubStatus) -> Result<crate::dirpub::PubChanges, String>;
    /// Every object agent `agent` publishes, and the cursor of the list.
    1572 => fn dirpub_list / DirpubList (agent: String) -> Result<crate::dirpub::PubListing, String>;
    // --- SNMP (1580-1599; crate::snmp, stgsvc/snmp/, docs/SNMP.md 3.5).
    // Reserved: 1581 snmp_change.
    /// The configuration the agent runs with, its users' keys unsealed
    /// and localized, or `Unchanged`: only to job `QTMSNMP` as `QTCP`.
    1580 => fn snmp_config / SnmpConfig (ask: crate::snmp::SnmpConfigAsk) -> Result<crate::snmp::SnmpConfigReply, String>;
    /// The engine's boots counted (`SNMPENGB` plus one, kept) and the
    /// new value: only to job `QTMSNMP` as `QTCP`; `TCP401E` at the most.
    1582 => fn snmp_boots / SnmpBoots () -> Result<u32, String>;
    /// The subagent's groups (`crate::snmp_host`): host resources,
    /// entities and QS400-MIB's data, read now; only to `QSNMPSA`.
    1584 => fn snmp_host / SnmpHost () -> Result<crate::snmp_host::SnmpHostData, String>;
    /// The SNMP log, operator messages and message traps
    /// (`crate::snmp::SnmpLogOp`): only to `QTMSNMP` and `QTMSNMPTRP`
    /// as `QTCP`.
    1583 => fn snmp_log / SnmpLog (op: crate::snmp::SnmpLogOp) -> Result<crate::snmp::SnmpLogReply, String>;
    /// A `SET` of `sysContact` or `sysLocation` kept (`None` leaves it):
    /// the new change counter. Only to `QTMSNMP` as `QTCP`.
    1586 => fn snmp_keep / SnmpKeep (contact: Option<String>, location: Option<String>) -> Result<u64, String>;
    /// The SNMP manager API's questions (`crate::snmp_mgr`): the
    /// versions allowed and a user's keys localized to an agent's
    /// engine; to any job, as IBM's `QTOMEAPI` reads the users.
    1587 => fn snmp_mgr / SnmpMgr (ask: crate::snmp_mgr::SnmpMgrAsk) -> Result<crate::snmp_mgr::SnmpMgrReply, String>;
    /// Navigator's and QAP's reads and changes of the SNMP configuration
    /// and starts and ends of its jobs (`crate::snmpadmin`), as the job's
    /// current user with the commands' authority and messages.
    1585 => fn snmp_admin / SnmpAdmin (op: crate::snmpadmin::SnmpAdminOp) -> crate::snmpadmin::SnmpAdminReply;
    // --- the QSI server (1600-1609, docs/QSID.md section 12)
    /// One QSI operation (`crate::qsi`): the identity, the pins and the
    /// pairing password, the system a console asks about.
    1600 => fn qsi / Qsi (op: crate::qsi::QsiOp) -> crate::qsi::QsiReply;
    // --- the application traces (1610-1619; crate::trace, stgsvc/nettrace.rs)
    /// Whether TCP/IP application `app` (`TRCTCPAPP`'s number: 1 `*FTP`,
    /// 4 `*TELNET`, 18 `*NTP`) is traced and collecting.
    1610 => fn apptrc_on / ApptrcOn (app: u8) -> bool;
    /// A server's records for application `app`, each kept when the
    /// trace's `USER`, `RMTNETADR` and `LCLNETADR` let it; `false` once
    /// the application is no longer traced.
    1611 => fn apptrc_emit / ApptrcEmit (app: u8, recs: Vec<crate::trace::AppRec>) -> bool;
}

/// What `machine` answers. Each string is empty when unknown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MachineInfo {
    /// `QSRLNBR`: the firmware's serial when it fits, else derived.
    pub serial: String,
    /// `QMODEL`, the Quartz model code (`QS40`).
    pub model: String,
    /// The firmware's genuine serial in full (a Dell service tag).
    pub hw_serial: String,
    /// The firmware's vendor and product (`Dell Inc. PowerEdge R240`).
    pub hw_model: String,
}

wire_struct!(MachineInfo {
    serial,
    model,
    hw_serial,
    hw_model,
});

// --- certificate types

/// What `cert_app` answers: the certificate a server presents (none
/// when `label` is empty) and the CAs it trusts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CertTrust {
    /// The label in `*SYSTEM`; empty for none.
    pub label: String,
    /// The chain, leaf first, DER.
    pub chain: Vec<Vec<u8>>,
    /// The private key, PKCS#8 DER.
    pub key: Vec<u8>,
    /// Client authentication: 0 none, 1 optional, 2 required.
    pub client_auth: u8,
    /// The trusted CAs, DER.
    pub roots: Vec<Vec<u8>>,
    /// The certificate is assigned to the application, not the store's
    /// default.
    pub assigned: bool,
}

wire_struct!(CertTrust {
    label,
    chain,
    key,
    client_auth,
    roots,
    assigned
});

// --- host server types

/// A QAP session: what `SignOnReply` carries.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct QapSession {
    /// The token, 32 bytes.
    pub token: Vec<u8>,
    /// Seconds it may stay detached.
    pub idle_secs: u32,
    /// The profile.
    pub profile: String,
    /// Its description.
    pub text: String,
    /// Its CCSID, the system's when it says `*SYSVAL`.
    pub ccsid: u16,
    /// `QDATFMT`.
    pub date_format: String,
    /// `QDATSEP`.
    pub date_separator: String,
    /// `QTIMSEP`.
    pub time_separator: String,
    /// The home directory.
    pub home_directory: String,
    /// Special authorities.
    pub special_authorities: Vec<String>,
}

impl std::fmt::Debug for QapSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QapSession")
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

wire_struct!(QapSession {
    token,
    idle_secs,
    profile,
    text,
    ccsid,
    date_format,
    date_separator,
    time_separator,
    home_directory,
    special_authorities
});

/// Why a QAP operation the service answers failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QapRefused {
    /// What the client is told: 4 `SignOnFailed`, 5 `PasswordExpired`,
    /// 6 `NotAuthorized`, 7 `NotFound`, 8 `InvalidRequest`, 11
    /// `SessionExpired`, 14 `InUse`, 1 `Error` (docs/QAP.md's values).
    pub status: u16,
    /// The message.
    pub msgid: String,
    /// Its first-level text as a 5250 display shows it; empty to take
    /// the message file's.
    pub text: String,
    /// Its values.
    pub data: Vec<String>,
}

wire_struct!(QapRefused {
    status,
    msgid,
    text,
    data
});

/// A host server sign-on that succeeded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostSignedOn {
    /// The profile.
    pub user: String,
    /// This sign-on, Unix seconds.
    pub now: u64,
    /// The one before, Unix seconds, 0 for none.
    pub previous: u64,
    /// When the password expires, Unix seconds, 0 for never.
    pub expires: u64,
    /// `QPWDEXPWRN`.
    pub warning_days: u32,
}

wire_struct!(HostSignedOn {
    user,
    now,
    previous,
    expires,
    warning_days
});

/// A host server sign-on refused: the datastream's return code and the
/// message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostRefused {
    /// Return code (`hostsvr::common::rc`).
    pub rc: u32,
    /// Message identifier.
    pub msgid: String,
    /// Its text.
    pub text: String,
}

wire_struct!(HostRefused { rc, msgid, text });

/// A search index topic: title, root words, panel group (`LIB/NAME`)
/// and help module.
pub type SchidxEntry = (String, Vec<String>, String, String);

// --- STRSQL types

/// What a statement run by `isql_run` left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IsqlReply {
    /// `SQLCODE`.
    pub sqlcode: i32,
    /// `SQLSTATE`.
    pub sqlstate: String,
    /// The message's identifier, blank for a statement that ran.
    pub msgid: String,
    /// The message's text.
    pub text: String,
    /// The statement's name (`SELECT`, `INSERT`, ...).
    pub statement: String,
    /// Rows changed.
    pub count: u64,
    /// A query's columns: name and SQL type.
    pub columns: Vec<(String, String)>,
    /// A query's rows, `None` for a null.
    pub rows: Vec<Vec<Option<String>>>,
    /// More rows than `max_rows` were left out.
    pub truncated: bool,
    /// The table a data change named, and its library, for the
    /// completion message.
    pub table: (String, String),
}

wire_struct!(IsqlReply {
    sqlcode,
    sqlstate,
    msgid,
    text,
    statement,
    count,
    columns,
    rows,
    truncated,
    table
});

/// A system reply list entry for `rpyl_entries`: sequence, message
/// identifier, compare data, its start, reply, dump.
pub type RpyRow = (u16, String, String, u16, String, bool);

/// A job's group for `grp_info`: the group's number, the job's group
/// job name, and every member (group job name, job number, text).
pub type GroupInfo = (u32, String, Vec<(String, u32, String)>);

/// A job at a display for `ws_set`/`ws_get`: job number, user, name
/// and side (1 primary, 2 secondary).
pub type WsJob = (u32, String, String, u8);

// --- panel data: work management types

/// One `WRKACTJOB` entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActJob {
    /// Shown under its subsystem.
    pub under: bool,
    /// The job.
    pub job: JobInfo,
    /// CPU % in the interval, tenths.
    pub cpu: u32,
    /// CPU used since it started, tenths of a second.
    pub cpu_secs: u64,
    /// Its pool's system number.
    pub pool: u16,
    /// `RUNPTY`.
    pub runpty: u8,
    /// Auxiliary I/O in the interval.
    pub aux_io: u64,
    /// Threads.
    pub threads: u32,
    /// Temporary storage, megabytes.
    pub tmp_mb: u64,
    /// Interactive transactions in the interval.
    pub txns: u64,
    /// Their average response time, tenths of a second.
    pub rsp: u64,
}

wire_struct!(ActJob {
    under,
    job,
    cpu,
    cpu_secs,
    pool,
    runpty,
    aux_io,
    threads,
    tmp_mb,
    txns,
    rsp
});

/// `WRKACTJOB`'s data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActJobs {
    /// The machine's CPU % in the interval, tenths.
    pub cpu: u32,
    /// The interval, seconds.
    pub elapsed: u64,
    /// The jobs in display order.
    pub jobs: Vec<ActJob>,
}

wire_struct!(ActJobs { cpu, elapsed, jobs });

/// One job for `DSPJOB` and `WRKJOB`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobDetail {
    /// The job.
    pub job: JobInfo,
    /// Its attributes.
    pub attrs: JobAttrs,
    /// CPU used, milliseconds.
    pub cpu_ms: u64,
    /// Threads.
    pub threads: u32,
    /// Temporary storage, megabytes.
    pub tmp_mb: u64,
    /// Auxiliary I/O requests.
    pub aux_io: u64,
    /// Its subsystem's pool identifier, 0 for none.
    pub sbs_pool: u8,
}

wire_struct!(JobDetail {
    job,
    attrs,
    cpu_ms,
    threads,
    tmp_mb,
    aux_io,
    sbs_pool
});

/// A display's data for `panel2_data`: the header's variables, then
/// the list's entries.
pub type PanelData = (Vec<(String, String)>, Vec<Vec<(String, String)>>);

// --- panels batch 2: programs, config, security, editors types

/// A panel's data: its variables, then each list's name and entries
/// as `(variable, value)` pairs.
pub type Sys2Data = (
    Vec<(String, String)>,
    Vec<(String, Vec<Vec<(String, String)>>)>,
);
/// A source member as SEU opens it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SrcMember {
    /// The file's real library.
    pub lib: String,
    /// The file.
    pub file: String,
    /// The member.
    pub member: String,
    /// Its source type; blank for none.
    pub srctype: String,
    /// Its text.
    pub text: String,
    /// The data length of a record.
    pub width: u32,
    /// Whether the member exists (a new one is added when saved).
    pub exists: bool,
    /// Sequence in hundredths, date `yymmdd`, data.
    pub records: Vec<(u32, u32, String)>,
}

wire_struct!(SrcMember {
    lib,
    file,
    member,
    srctype,
    text,
    width,
    exists,
    records
});

// --- STRDBG screens types

/// One module of a program under debug.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DbgModule {
    /// The module.
    pub name: String,
    /// The source lines; empty when not available.
    pub lines: Vec<String>,
    /// `(line, statement)` pairs.
    pub stmts: Vec<(u32, u32)>,
    /// The view the module was compiled with (`DBGVIEW`).
    pub view: String,
    /// The statements its debug code has, in order.
    pub present: Vec<u32>,
}

wire_struct!(DbgModule {
    name,
    lines,
    stmts,
    view,
    present
});

/// A call stack entry of a serviced job.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DbgFrameRow {
    /// `LIB/NAME`.
    pub program: String,
    /// The module.
    pub module: String,
    /// The procedure.
    pub procedure: String,
    /// The statement.
    pub stmt: u32,
    /// The program runs its debug variant.
    pub debug: bool,
}

wire_struct!(DbgFrameRow {
    program,
    module,
    procedure,
    stmt,
    debug
});

/// A variable of a serviced job's stop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DbgVarRow {
    /// Its name.
    pub name: String,
    /// Its type.
    pub kind: String,
    /// `EVAL`'s view.
    pub value: String,
    /// It has parts.
    pub expandable: bool,
}

wire_struct!(DbgVarRow {
    name,
    kind,
    value,
    expandable
});

/// A program under debug.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DbgProgram {
    /// Its library.
    pub lib: String,
    /// Its name.
    pub name: String,
    /// `*PGM` or `*SRVPGM`.
    pub kind: String,
    /// Its modules.
    pub modules: Vec<DbgModule>,
}

wire_struct!(DbgProgram {
    lib,
    name,
    kind,
    modules
});

/// What a servicing job asks of the job it services.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DbgOrder {
    /// `STRDBG`: a program, `LIB/NAME`, under debug.
    Start {
        /// The program.
        program: String,
        /// `UPDPROD`.
        updprod: bool,
    },
    /// `ENDDBG`.
    End,
    /// The breakpoints now: program and statement.
    Breakpoints {
        /// The list.
        list: Vec<(String, u32)>,
    },
    /// Go on from a stop.
    Resume {
        /// Step rather than run.
        step: bool,
        /// Into calls.
        into: bool,
    },
    /// Evaluate a variable at the stop.
    Eval {
        /// The expression with its format suffix.
        expr: String,
    },
    /// The call stack at the stop: answered with `Frames`.
    Frames,
    /// A stack entry's variables: answered with `Vars`.
    Vars {
        /// The entry, 0 the newest.
        frame: u32,
        /// A structure or array to expand; empty for the entry's own.
        parent: String,
    },
    /// `EVAL` in a stack entry: answered with `Value`.
    EvalAt {
        /// The entry, 0 the newest.
        frame: u32,
        /// The expression.
        expr: String,
    },
    /// Go on from a stop to the next statement of a caller.
    StepOut,
}

ipc::wire_enum!(DbgOrder {
    0 => Start { program, updprod },
    1 => End,
    2 => Breakpoints { list },
    3 => Resume { step, into },
    4 => Eval { expr },
    5 => Frames,
    6 => Vars { frame, parent },
    7 => EvalAt { frame, expr },
    8 => StepOut,
});

/// What a serviced job tells the job servicing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DbgEvent {
    /// Stopped at a statement.
    Stopped {
        /// `LIB/NAME`.
        program: String,
        /// The procedure.
        procedure: String,
        /// The statement.
        stmt: u32,
    },
    /// The answer to an order (`EVAL`'s value, `STRDBG`'s result).
    Answer {
        /// The text.
        text: String,
    },
    /// The program ended or the job went on running.
    Running,
    /// The call stack, the newest entry first.
    Frames {
        /// The entries.
        list: Vec<DbgFrameRow>,
    },
    /// A stack entry's variables.
    Vars {
        /// The variables.
        list: Vec<DbgVarRow>,
        /// Why there are none; empty when there are.
        error: String,
    },
    /// `EvalAt`'s value.
    Value {
        /// As `EVAL` shows it.
        text: String,
        /// Why there is none; empty when there is.
        error: String,
    },
}

ipc::wire_enum!(DbgEvent {
    0 => Stopped { program, procedure, stmt },
    1 => Answer { text },
    2 => Running,
    3 => Frames { list },
    4 => Vars { list, error },
    5 => Value { text, error },
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compile_diagnostic_crosses_the_wire_whole() {
        let d = compdiag::Diagnostic {
            at: compdiag::Where::Member(compdiag::MemberName {
                library: "QGPL".into(),
                file: "QRPGLESRC".into(),
                member: "COPYME".into(),
            }),
            line: 42,
            column: 9,
            end_line: 0,
            end_column: 12,
            severity: 30,
            id: "RNF7030".into(),
            text: "X is not defined.".into(),
            help: "Declare it.".into(),
        };
        let reply = CmdReply {
            diagnostics: vec![d.clone().into(), compdiag::Diagnostic::default().into()],
            ..CmdReply::default()
        };
        let back: CmdReply = ipc::decode(&ipc::encode(&reply)).expect("decodes");
        let diags: Vec<compdiag::Diagnostic> =
            back.diagnostics.into_iter().map(Into::into).collect();
        assert_eq!(diags, vec![d, compdiag::Diagnostic::default()]);
    }
}
