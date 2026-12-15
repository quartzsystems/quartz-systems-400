// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Help windows: one topic per key, Quartz-written.

use std::fmt::Write as _;

use qsweb::html::esc;

/// A help topic: key, title, body HTML.
pub struct Topic {
    /// The key in `/help/<key>`.
    pub key: &'static str,
    /// The title.
    pub title: &'static str,
    /// The body, HTML.
    pub body: &'static str,
}

/// Every topic.
pub const TOPICS: &[Topic] = &[
    Topic {
        key: "home",
        title: "System status",
        body: "<p>An overview of the system: its identity, storage, activity and what needs attention. Every value links to the page that shows it in detail.</p>\n\
<h2>Elapsed interval</h2>\n<p>CPU use is measured from the previous time you displayed this page to now, as on the 5250 system status display. <b>Refresh</b> starts a new interval.</p>\n\
<h2>Auto-refresh</h2>\n<p>Choose a number of seconds and press <b>Apply</b> to reload the page by itself; choose <b>Off</b> to stop.</p>",
    },
    Topic {
        key: "notauth",
        title: "Not authorized",
        body: "<p>The function you chose needs an authority your user profile does not have. The page names the function, the object and the authority required. The attempt is written to the audit journal.</p>\n<p>Ask your security officer to grant the authority, or sign on with a profile that has it.</p>",
    },
    Topic {
        key: "error",
        title: "Messages",
        body: "<p>A message identifier such as <span class=\"mono\">CPF1321</span> links to its full text: the message, its cause and what to do about it.</p>",
    },
    // Work management.
    Topic {
        key: "jobs",
        title: "Active jobs",
        body: "<p>The jobs running now, as the 5250 active jobs display shows them. Choose a subsystem, user, job name (a name ending in <span class=\"mono\">*</span> matches every name starting so) or status and press <b>Go</b>; column headings sort.</p>\n<h2>Elapsed interval</h2>\n<p>CPU % is measured over the elapsed interval. <b>Refresh</b> starts a new one.</p>\n<h2>Actions</h2>\n<p>Hold, Release and End run the job commands as you, after a page that shows the command. Ending or holding another user's job needs special authority <span class=\"mono\">*JOBCTL</span>.</p>",
    },
    Topic {
        key: "endjob",
        title: "Ending a job",
        body: "<p><b>Controlled</b> lets the job's programs see that it is ending and finish their work; after the delay time it ends immediately. <b>Immediate</b> ends it at once, without cleanup. Spooled files are kept unless you choose to delete them; the maximum log entries limit what the job log keeps.</p>",
    },
    Topic {
        key: "confirm",
        title: "Confirmations",
        body: "<p>A confirmation names what the command acts on and shows the command itself. <b>OK</b> runs it with your authority; <b>Cancel</b> returns without running it.</p>",
    },
    Topic {
        key: "job",
        title: "Job properties",
        body: "<p>One job, tab by tab: its attributes, performance, library list, job log, spooled files, locks and call stack. On <b>General</b>, <b>Apply</b> changes the run priority, time slice, logging and inquiry reply of the job.</p>\n<h2>Job log</h2>\n<p>The job log as printed, message identifiers linked to their text. <b>Show</b> narrows it by severity or type, <b>Last</b> keeps the newest messages, <b>Display second level</b> adds each message's cause and recovery.</p>",
    },
    Topic {
        key: "jobq",
        title: "Job queues",
        body: "<p>Job queues and the jobs waiting on them. A held queue starts no jobs until released. <b>Clear</b> removes every waiting job and asks first.</p>",
    },
    Topic {
        key: "sbs",
        title: "Subsystems",
        body: "<p>Every subsystem description and whether it runs. <b>End</b> ends a subsystem and every job in it, after a confirmation; <b>Start</b> starts one. Both need special authority <span class=\"mono\">*JOBCTL</span>.</p>",
    },
    Topic {
        key: "sbs-props",
        title: "Subsystem properties",
        body: "<p>A subsystem description's attributes, pools, routing entries, autostart, workstation and prestart job entries. Changes run the commands that change the description; most take effect when the subsystem next starts.</p>",
    },
    Topic {
        key: "outq",
        title: "Output queues",
        body: "<p>Output queues and how many spooled files each holds. <b>Open</b> lists the files; a held queue sends nothing to its writer. <b>Clear</b> deletes every file on the queue and asks first.</p>",
    },
    Topic {
        key: "splf",
        title: "Spooled files",
        body: "<p>The spooled files on a queue or of a job. <b>View</b> shows a file as printed; <b>Move</b> sends it to another output queue; <b>Delete</b> asks first. Other users' files need special authority <span class=\"mono\">*SPLCTL</span> or <span class=\"mono\">*JOBCTL</span>.</p>",
    },
    Topic {
        key: "splf-view",
        title: "Viewing a spooled file",
        body: "<p>One page at a time, 132 columns exactly as spooled. Type a page number and press <b>Go</b>, or use Previous and Next. <b>Find</b> searches from the page shown to the end, then from the start. The file is also available as PDF and as text.</p>",
    },
    Topic {
        key: "writers",
        title: "Printers",
        body: "<p>Printers and their writers. A writer prints the files of its output queue on its printer; <b>End writer</b> stops it and <b>Vary off</b> makes the printer unavailable, both after a confirmation.</p>",
    },
    Topic {
        key: "jobscde",
        title: "Scheduled jobs",
        body: "<p>Job schedule entries: a command submitted as a job at the times given. A held entry submits nothing until released. <b>Submit now</b> submits the job once without changing its schedule.</p>",
    },
    // Security and software.
    Topic {
        key: "audit",
        title: "Audit journal",
        body: "<p>The entries of the security audit journal, newest first, as the 5250 command prints them. Choose an entry type, a user and the first and last day, then press <b>Go</b>. <b>Download as CSV</b> gives every entry that matches. Reading the journal needs special authority <span class=\"mono\">*AUDIT</span>.</p>",
    },
    Topic {
        key: "licpgm",
        title: "Licensed programs",
        body: "<p>The products the system knows and whether each is installed. <b>Show</b> lists the installed ones, the ones on an image catalog, or those not installed. <b>Install</b> installs a product from the image catalog chosen and <b>Delete</b> removes one; both show the command first.</p>\n<h2>License keys</h2>\n<p><b>Display license keys</b> lists the keys the system holds: product, term, feature, usage limit and expiration.</p>",
    },
    Topic {
        key: "ptf",
        title: "PTFs",
        body: "<p>The program temporary fixes on the system and their status. <b>Load</b>, <b>Apply</b> and <b>Remove</b> run the PTF commands after a page that shows them; a PTF whose IPL action is delayed takes effect at the next IPL. <b>Cover letter</b> shows what a fix changes.</p>\n<h2>Check for fixes</h2>\n<p>Asks the Quartz Systems update server which fixes this system lacks. The answer is on the <b>Fixes</b> page.</p>",
    },
    Topic {
        key: "fixes",
        title: "Fixes",
        body: "<p>The fixes the Quartz Systems update server offers that this system does not have, from the last check. <b>Download</b> orders a fix; it is loaded from the save file the order leaves. The server, the automatic check and a proxy are set below; <b>Apply</b> keeps the page, <b>OK</b> returns to the PTFs.</p>",
    },
    // Database.
    Topic {
        key: "sql",
        title: "Run SQL",
        body: "<p>Type one SQL statement and press <b>Run</b>. It runs with your user profile's authority, with the schema chosen as the default for unqualified names, the naming chosen (<span class=\"mono\">*SQL</span>: <span class=\"mono\">schema.table</span>; <span class=\"mono\">*SYS</span>: <span class=\"mono\">library/file</span>) and the isolation level chosen.</p>\n<h2>Results</h2>\n<p>A query shows at most 500 rows; <b>Download as CSV</b> runs it again and gives every row. Column headings sort the rows shown. <b>Explain</b> shows how the statement would run without running it.</p>\n<h2>Previous statements</h2>\n<p>Your last 50 statements, newest first. Choose one to put it back in the statement box. They are kept while the server runs.</p>",
    },
    Topic {
        key: "db",
        title: "Schemas",
        body: "<p>The schemas (libraries) you may see, and in the one chosen its tables, views, indexes and procedures from the system catalog. Choose a table to see its columns, constraints, indexes, triggers and attributes, or its data.</p>",
    },
    Topic {
        key: "db-table",
        title: "Table",
        body: "<p>A table as the system catalog describes it, tab by tab. <b>Generate SQL (DDL)</b> shows the statements that create the table. <b>Run SQL</b> starts a query of the table.</p>",
    },
    Topic {
        key: "db-data",
        title: "Viewing table data",
        body: "<p>The table's rows, 25 a page, read with the statement shown and your authority. Type a condition in <b>Where</b> (for example <span class=\"mono\">STATUS = 'SPARE'</span>) and press <b>Apply</b> to narrow them. <b>Edit in Run SQL</b> opens the statement there.</p>",
    },
    // Messages.
    Topic {
        key: "msgq",
        title: "Message queue",
        body: "<p>The messages on a queue, newest first. Inquiry messages still waiting for a reply are bold and offer <b>Reply</b>. Choose another queue, a type or the first date to show and press <b>Go</b>.</p>\n<h2>Actions</h2>\n<p><b>Remove</b> removes one message; <b>Clear queue...</b> removes them all, keeping the inquiries waiting unless you choose otherwise. Both show the command first.</p>",
    },
    Topic {
        key: "mymsgs",
        title: "My messages",
        body: "<p>The messages on your user profile's message queue. <b>Send message</b> sends a message to a user or a message queue; an inquiry's reply comes back to your queue.</p>",
    },
    Topic {
        key: "message",
        title: "Message details",
        body: "<p>One message: who sent it, from which job and program, and its full text. For an inquiry waiting for its reply, type one of the valid replies and press <b>Reply</b>; an empty reply sends the default. A message answered already cannot be answered again.</p>",
    },
    Topic {
        key: "qhst",
        title: "History log",
        body: "<p>The system's history log, newest first, as the 5250 display prints it. Narrow it by period, message identifier (a name ending in <span class=\"mono\">*</span> is generic), lowest severity or job, and press <b>Go</b>.</p>",
    },
    // Users and groups.
    Topic {
        key: "users",
        title: "Users",
        body: "<p>The user profiles on the system. Filter by name (generic with <span class=\"mono\">*</span>), status, class or group, primary or supplemental. <b>Delete</b> asks what to do with the objects the profile owns.</p>",
    },
    Topic {
        key: "user",
        title: "User properties",
        body: "<p>One user profile, tab by tab. <b>Apply</b> changes what you changed with one command; creating or changing profiles needs special authority <span class=\"mono\">*SECADM</span>, and you can give only the special authorities you have.</p>\n<h2>Reset password</h2>\n<p>Type the new password and press <b>Reset password...</b>; choose <b>Set to expired</b> so that the user must change it at the next sign-on.</p>",
    },
    Topic {
        key: "createuser",
        title: "Create user",
        body: "<p>Five steps to a new user profile. <b>Back</b> and <b>Next</b> keep what you typed; <b>Cancel</b> forgets it. The last step shows the command that <b>Create</b> runs and can also create the home directory and the message queue.</p>",
    },
    Topic {
        key: "groups",
        title: "Groups",
        body: "<p>Group profiles: profiles other users name as their group. <b>Members</b> lists the users whose primary or supplemental group it is. A group with members cannot be deleted.</p>",
    },
    Topic {
        key: "autl",
        title: "Authorization lists",
        body: "<p>Authorization lists secure objects with one list of users and their authorities. <b>Open</b> shows and changes the entries, <b>Objects</b> the objects the list secures.</p>",
    },
    // System.
    Topic {
        key: "sysval",
        title: "System values",
        body: "<p>The system values by category. <b>Change</b> shows a value with the values it accepts in grey; <b>OK</b> runs <span class=\"mono\">CHGSYSVAL</span> as you, which writes an <span class=\"mono\">SV</span> entry to the audit journal. A value marked <span class=\"mono\">(IPL)</span> takes effect at the next IPL. Security values need special authority <span class=\"mono\">*SECADM</span>.</p>",
    },
    Topic {
        key: "disk",
        title: "Disk status",
        body: "<p>The auxiliary storage pools and the disk units in them, with how full each is. A bar turns red at 70 %. <b>Reset</b> restarts your I/O counters, which Disk activity measures from.</p>",
    },
    Topic {
        key: "hdwrsc",
        title: "Hardware resources",
        body: "<p>The hardware as a tree: the system unit, its I/O processors, their adapters and the devices on them. <b>Vary on</b> and <b>Vary off</b> run <span class=\"mono\">VRYCFG</span> for the lines, controllers and devices over a resource, after a confirmation.</p>",
    },
    Topic {
        key: "time",
        title: "Time management",
        body: "<p>The time zone, the date and time formats and how the clock is kept right. <b>Apply</b> runs <span class=\"mono\">CHGSYSVAL</span> for each value you changed and <span class=\"mono\">CHGNTPA</span> for the time servers (special authority <span class=\"mono\">*IOSYSCFG</span>).</p>",
    },
    Topic {
        key: "power",
        title: "Power down / IPL",
        body: "<p>Ends every job and powers the system down, then IPLs it again or leaves it off, as <span class=\"mono\">PWRDWNSYS</span> does (special authority <span class=\"mono\">*JOBCTL</span>). <b>Controlled</b> gives jobs the delay to end on their own; <b>Immediately</b> ends them at once. The <b>IPL source</b> <span class=\"mono\">*PANEL</span> starts the image the system would start next, which after applying a Licensed Internal Code PTF is the new one; A and B name a slot. A confirmation shows what will happen before anything runs.</p>",
    },
    // Network.
    Topic {
        key: "tcp",
        title: "TCP/IP configuration",
        body: "<p>The host and domain names, name servers and datagram forwarding. <b>Apply</b> runs <span class=\"mono\">CHGTCPDMN</span> and <span class=\"mono\">CHGTCPA</span> for what you changed; changing TCP/IP needs special authority <span class=\"mono\">*IOSYSCFG</span>.</p>",
    },
    Topic {
        key: "tcpifc",
        title: "TCP/IP interfaces",
        body: "<p>The system's internet addresses. <b>Start</b> and <b>End</b> run <span class=\"mono\">STRTCPIFC</span> and <span class=\"mono\">ENDTCPIFC</span>; <b>Add...</b>, <b>Change</b> and <b>Remove</b> change the configuration. Addresses the system makes itself cannot be removed.</p>",
    },
    Topic {
        key: "tcprte",
        title: "TCP/IP routes",
        body: "<p>Where traffic for other networks goes. <span class=\"mono\">*DFTROUTE</span> carries everything no other route matches. A route is inactive while its interface is.</p>",
    },
    Topic {
        key: "servers",
        title: "Servers",
        body: "<p>The TCP servers and the ports they listen on. <b>Start</b>, <b>End</b> and <b>Restart</b> run <span class=\"mono\">STRTCPSVR</span> and <span class=\"mono\">ENDTCPSVR</span>; <b>Properties</b> sets whether a server starts with TCP/IP, through the server's own command (such as <span class=\"mono\">CHGTELNA</span>) or, for a server without one such as NetServer, <span class=\"mono\">CHGTCPSVR</span>; either needs special authority <span class=\"mono\">*IOSYSCFG</span>. The HTTP server's instances are managed in HTTP Server Administration.</p>",
    },
    Topic {
        key: "netdiag",
        title: "Diagnostics",
        body: "<p>Tests of the network as this system sees it, each run on the system as your user profile. Every field is checked before anything runs, and every test is bounded: a few packets, hops and seconds, at most two tests of yours running at once and ten started a minute.</p>\n\
<h2>Ping</h2>\n<p>Sends echo requests to the remote system, as <span class=\"mono\">PING</span> does, and shows the replies and their times.</p>\n\
<h2>Trace route</h2>\n<p>Finds the routers on the way to the remote system, as <span class=\"mono\">TRACEROUTE</span> does: each hop's address, its name when names are looked up, and each probe's time (<span class=\"mono\">*</span> when nothing answered).</p>\n\
<h2>DNS lookup</h2>\n<p>Asks the name servers for a record, as <span class=\"mono\">DIG</span> does, and shows the answer in sections and the addresses the name resolves to. Leave the name server blank to ask the ones TCP/IP is configured with (<span class=\"mono\">CHGTCPDMN</span>); type <span class=\"mono\">PTR</span> with an address finds its name.</p>\n\
<h2>Connection test</h2>\n<p>A QS/400 addition. Opens a TCP connection to the port and closes it again, with the time it took. With <b>TLS handshake</b> checked it also completes a TLS handshake and shows the protocol, the cipher suite and the server's certificate: subject, issuer, validity, alternative names and fingerprint. The certificate is shown, not checked, so that an expired or self-signed one can be seen.</p>\n\
<h2>Connections and listeners</h2>\n<p>The connections and listening ports, as <span class=\"mono\">NETSTAT OPTION(*CNN)</span> shows them, filtered by local port, the start of the remote address and state. The job links to its page under Active jobs.</p>\n\
<h2>Neighbour table</h2>\n<p>The addresses each line has seen recently and their link addresses (ARP for IPv4, neighbour discovery for IPv6).</p>\n\
<h2>Communications trace</h2>\n<p>Collects the frames a line sends and receives (<span class=\"mono\">STRCMNTRC</span>, <span class=\"mono\">ENDCMNTRC</span>, <span class=\"mono\">DLTCMNTRC</span>). <b>Download</b> writes the trace with <span class=\"mono\">DMPCMNTRC</span> in pcap format, which packet analyzers read. The trace needs special authority <span class=\"mono\">*SERVICE</span>.</p>",
    },
    Topic {
        key: "netdiagrun",
        title: "Diagnostic",
        body: "<p>One diagnostic you started: the command it stands for, its status and what it has found so far. While it runs the page reloads itself every few seconds; <b>Cancel</b> ends it, keeping what it found. A diagnostic that reaches its time limit ends by itself. Results are kept for ten minutes after a diagnostic ends.</p>",
    },
    // NetServer.
    Topic {
        key: "netsvr",
        title: "NetServer",
        body: "<p>NetServer shares directories and output queues with Windows, macOS and Linux clients over SMB. The page shows whether its job <span class=\"mono\">QZLSSERVER</span> runs, and its attributes.</p>\n<h2>Current and pending</h2>\n<p><b>Current</b> is what the server uses now. <b>Apply</b> makes the values you typed <b>pending</b>: they take effect when NetServer is started with <b>Start and apply pending values</b>, or at the next IPL. Each change is checked by the NetServer API that makes it, which needs special authority <span class=\"mono\">*IOSYSCFG</span>; the guest profile also needs <span class=\"mono\">*SECADM</span>.</p>\n<h2>Attributes</h2>\n<p>The server and domain names are what clients see. A <b>guest user profile</b> lets clients without a profile in; it may have no special authority. Sessions with no open files end after the <b>idle time-out</b>. <b>Message authentication</b> 2 requires signing, <b>encrypted connections</b> 1 requires SMB 3 encryption for every client, and the <b>server authorization list</b> limits NetServer to the users with <span class=\"mono\">*USE</span> to it. <b>Allow NetBIOS</b> also answers on port 139; the <b>SMB2 minimum dialect</b> refuses clients that offer only older dialects; <b>log sign-on messages</b> sends a message to <span class=\"mono\">QSYSOPR</span> at each sign-on.</p>\n<h2>Start and End</h2>\n<p><b>End...</b> ends the server and every session, after a confirmation. Starting it enables every user disabled for NetServer again.</p>\n<h2>Start when TCP/IP is started</h2>\n<p>Whether starting TCP/IP (<span class=\"mono\">STRTCP</span>, or <span class=\"mono\">STRTCPSVR SERVER(*AUTOSTART)</span>) starts NetServer too. <b>Change</b> runs <span class=\"mono\">CHGTCPSVR SVRSPCVAL(*NETSVR) AUTOSTART()</span>, which needs special authority <span class=\"mono\">*IOSYSCFG</span>; it takes effect the next time TCP/IP starts.</p>",
    },
    Topic {
        key: "nsshares",
        title: "File shares",
        body: "<p>The directories NetServer shares. <b>Properties</b> changes a share and <b>Remove</b> stops sharing it (the directory stays); <b>Add file share...</b> shares another. Changes take effect at once.</p>\n<h2>Who may share</h2>\n<p>Users with special authority <span class=\"mono\">*IOSYSCFG</span> may share any directory; others only directories they own.</p>\n<h2>Fields</h2>\n<p>The <b>share name</b> is up to 12 characters, without the characters Windows reserves. <b>Access</b> read only or read/write is the most a client gets; the directory's own authority still applies. <b>Maximum users</b> limits the connections at once (<span class=\"mono\">*NOMAX</span> for none). With <b>text conversion</b>, files with the <b>extensions</b> listed are converted between their CCSID and the <b>text CCSID</b> as clients read and write them. <b>Encryption required</b> admits only clients that encrypt; an <b>authorization list</b> admits only the users with <span class=\"mono\">*USE</span> to it.</p>",
    },
    Topic {
        key: "nsprtshr",
        title: "Print shares",
        body: "<p>The output queues NetServer shares as printers. What a client prints becomes a spooled file on the <b>output queue</b>, of the <b>spooled file type</b> chosen (<span class=\"mono\">*AUTO</span> senses it from the data). The <b>printer driver</b> is the name clients are told to install; a <b>printer file</b> gives the spooled files its attributes. Users with special authority <span class=\"mono\">*IOSYSCFG</span> may share any output queue, others only queues they own.</p>",
    },
    Topic {
        key: "nssessions",
        title: "NetServer sessions",
        body: "<p>Each client signed on to NetServer: its workstation name, the user, whether it came in as the guest, its connections to shares and the files open through them. <b>Connections</b> shows a session's shares and open files. <b>End</b> disconnects the client after a confirmation (special authority <span class=\"mono\">*IOSYSCFG</span>); files it has open are closed.</p>",
    },
    Topic {
        key: "nsdisabled",
        title: "Users disabled for NetServer",
        body: "<p>After as many wrong passwords in a row as system value <span class=\"mono\">QMAXSIGN</span> allows, NetServer disables the user for NetServer only: 5250 and other sign-ons still work. <b>Enable</b> lets the user sign on to NetServer again; it needs <span class=\"mono\">*OBJMGT</span> and <span class=\"mono\">*USE</span> authority to the user profile. Starting NetServer enables every user again.</p>",
    },
    // NFS.
    Topic {
        key: "nfs",
        title: "NFS exports",
        body: "<p>The directories NFS clients may mount, with the options each was exported with. An export lasts until it is removed or the system is started again; to have it back after an IPL, keep it in <span class=\"mono\">/etc/exports</span> (<b>Update /etc/exports</b>) and export everything in that file from the startup program, or with <b>Export all from /etc/exports</b>. Every change is the command <span class=\"mono\">EXPORTFS</span>, which needs special authority <span class=\"mono\">*IOSYSCFG</span>; the NFS server reads the new table at once.</p>\n\
<h2>Options</h2>\n<p><b>Read only</b> lets clients read; the <b>read-write hosts</b> may still write. Only the <b>access hosts</b> may mount the export (blank: any host). The root user of a <b>root host</b> is <span class=\"mono\">QSECOFR</span>; elsewhere root, and any user whose UID no profile has, is the <b>anonymous UID</b> (blank: profile <span class=\"mono\">QNFSANON</span>'s; -1 refuses them). <b>No set-user-ID</b> clears those bits on files clients make. Hosts are names, addresses, <span class=\"mono\">@network/length</span> or netgroups of <span class=\"mono\">/etc/netgroup</span>, separated by colons.</p>\n\
<h2>NFS version 4</h2>\n<p>Version 4 clients see the exports under one tree. The <b>pseudo-root</b> export is its root, <b>NFS root</b> where it starts, and the <b>export name</b> the name a client sees the directory by. The <b>public file handle</b> is the one clients may use without mounting.</p>\n\
<h2>Host options</h2>\n<p>For a host, the CCSID file data is converted to (<span class=\"mono\">*BINARY</span>: no conversion), the CCSID of path names (<span class=\"mono\">*ASCII</span>: the job's ASCII CCSID), and whether writes reach the disk before the client is answered (<span class=\"mono\">*SYNC</span>).</p>",
    },
    Topic {
        key: "nfsservers",
        title: "NFS servers",
        body: "<p>The jobs that serve NFS, by type, in the order they are started: the RPC binder (port 111) that clients ask for the others' ports, the block I/O jobs of this system's own NFS mounts, the NFSv4 identity mapping, the NFS server (port 2049), the mount daemon, the network status monitor and the lock manager. They run in subsystem <span class=\"mono\">QSYSWRK</span>.</p>\n\
<h2>Start and End</h2>\n<p><b>Start</b> runs <span class=\"mono\">STRNFSSVR</span> for the type, starting the binder first when the type needs it, and waits until its jobs are ready; <b>End</b> runs <span class=\"mono\">ENDNFSSVR</span>. Both need special authority <span class=\"mono\">*IOSYSCFG</span>. Nothing starts NFS at an IPL unless the startup program does.</p>",
    },
    Topic {
        key: "nfsmounts",
        title: "Mounted file systems",
        body: "<p>Every file system mounted in the integrated file system: the system's own, user-defined file systems and NFS exports of other systems. For an NFS mount, <b>Server</b> says whether the server answers.</p>\n\
<h2>Mount and Unmount</h2>\n<p><b>Mount NFS file system</b> runs <span class=\"mono\">MOUNT TYPE(*NFS)</span>: the server's name or address, the directory it exports, an existing directory here to mount it over, and the options (for example <span class=\"mono\">ro</span>, <span class=\"mono\">soft</span>, <span class=\"mono\">vers=4</span>). <b>Unmount</b> runs <span class=\"mono\">UNMOUNT</span>, refused while anything in the file system is open. Both need special authority <span class=\"mono\">*IOSYSCFG</span>. Mounts last until the next IPL.</p>",
    },
    // The directory server.
    Topic {
        key: "dirsrv",
        title: "Directory server instances",
        body: "<p>The LDAP directory server instances of this system, from the instance list. Each runs as a job of its own name in subsystem <span class=\"mono\">QSYSWRK</span>, listens on its port (389 by default) and, once a certificate is assigned to application ID <span class=\"mono\">QS400_DIRECTORY_SERVER</span>, on its secure port (636). Every system has <span class=\"mono\">QUSRDIR</span>.</p>\n\
<h2>Start, End and Restart</h2>\n<p><b>Start</b> runs <span class=\"mono\">STRTCPSVR SERVER(*DIRSRV) INSTANCE()</span> for the instance, <b>End</b> runs <span class=\"mono\">ENDTCPSVR</span>, and <b>Restart</b> both, so the instance reads the changes made to its configuration. They need special authority <span class=\"mono\">*IOSYSCFG</span>. An instance set to start automatically starts with <span class=\"mono\">STRTCPSVR SERVER(*AUTOSTART)</span> when the directory server is an autostart server.</p>",
    },
    Topic {
        key: "dsprops",
        title: "Directory server properties",
        body: "<p>The settings of the instance's configuration file. Reading them needs special authority <span class=\"mono\">*IOSYSCFG</span>; changing them <span class=\"mono\">*ALLOBJ</span> and <span class=\"mono\">*IOSYSCFG</span>, as <span class=\"mono\">CHGDIRSVRA</span> does. A change is written to the file at once and used when the instance next starts, except the limits and logging, which apply at once. <b>Apply</b> keeps the page open; <b>OK</b> returns to the instances.</p>\n\
<h2>Connections and security</h2>\n<p><b>Security</b> <span class=\"mono\">none</span> serves plain LDAP on the port; <span class=\"mono\">SSL</span> serves LDAPS on the secure port; <span class=\"mono\">TLS</span> adds StartTLS on the port; <span class=\"mono\">SSLTLS</span> both. TLS needs a certificate assigned in the certificate store. With <b>Allow anonymous binds</b> off, a client must bind before it can search.</p>\n\
<h2>Searches</h2>\n<p>The size and time limits cap what one search returns (the administrator is not limited). Paged and sorted results may be kept to the administrator. Persistent searches follow changes as they are made.</p>\n\
<h2>Data</h2>\n<p><b>Schema checking</b> <span class=\"mono\">V3</span> holds every entry to the schema strictly; <span class=\"mono\">V3_lenient</span> lets an entry omit its structural class's superclasses. <b>Password encryption</b> is how new <span class=\"mono\">userPassword</span> values are kept; <span class=\"mono\">ssha512</span> is the strongest. With a <b>change log</b> size, changes are kept under <span class=\"mono\">cn=changelog</span>. <b>Referrals</b> are where a client is sent for a name outside every suffix.</p>",
    },
    Topic {
        key: "dsadmin",
        title: "Directory server administrator",
        body: "<p>The administrator binds with every right on the directory. Until it has a password nobody can bind as it. <span class=\"mono\">*ADMINDN</span> sets the administrator's password; <span class=\"mono\">*NEWDN</span> makes the DN typed the administrator, with the password; <span class=\"mono\">*UPDATEDN</span> sets the update DN's password. The password is kept as a salted SHA-512 hash. It needs special authorities <span class=\"mono\">*ALLOBJ</span> and <span class=\"mono\">*IOSYSCFG</span>, as <span class=\"mono\">CHGDIRSVRA</span>, which does the same from a command line.</p>",
    },
    Topic {
        key: "dssuffixes",
        title: "Directory server suffixes",
        body: "<p>The top names the instance serves, by backend: the directory's own entries, the system's user profiles under <span class=\"mono\">os400-sys=</span>, the schema and the configuration. <b>Add suffix</b> adds a name for entries of your own, such as <span class=\"mono\">dc=example,dc=com</span>; a suffix may not lie inside or above another. <b>Remove</b> takes a suffix of your own out of the configuration; its entries stay in the instance's store. Both are used when the instance next starts.</p>",
    },
    Topic {
        key: "dsindexes",
        title: "Directory server indexes",
        body: "<p>Indexes make searches on an attribute fast: <b>presence</b> keys for filters such as <span class=\"mono\">(mail=*)</span>, <b>equality</b> keys for <span class=\"mono\">(uid=jsmith)</span>, <b>substring</b> keys for <span class=\"mono\">(cn=*smith*)</span>. Six attributes are always indexed. A new or changed index is built when the instance next starts.</p>",
    },
    Topic {
        key: "dsschema",
        title: "Directory server schema",
        body: "<p>The attribute types and object classes entries are made of. The list shows the definitions added since the schema was shipped; type part of a name, or choose <b>All</b>, to see the others. <b>Properties</b> shows a definition; <b>Remove</b> takes it out of the schema, which is refused while another definition uses it and for those the server needs.</p>\n\
<h2>Add definition</h2>\n<p>Type the definition in the form <span class=\"mono\">cn=schema</span> publishes, with an OID of your organization's own arc and a name no other definition has. It is used at once and kept in the instance's modified schema file.</p>",
    },
    Topic {
        key: "dsaccess",
        title: "Directory entry access",
        body: "<p>Who may do what to an entry. An entry has an access control list of its own, or takes the one of the nearest entry above it whose list applies below; with none, everyone may read, search and compare its normal attributes. Its owners have every right on it and, when theirs apply below, on the entries under it; the administrator owns what nobody else does.</p>\n\
<h2>Values</h2>\n<p>One value a line. An ACL value names a subject (<span class=\"mono\">access-id:</span>, <span class=\"mono\">group:</span> or <span class=\"mono\">role:</span> and a DN, or <span class=\"mono\">group:cn=anybody</span>, <span class=\"mono\">group:cn=authenticated</span>) and rights: <span class=\"mono\">object:ad</span> to add and delete entries, and for an attribute class (<span class=\"mono\">normal</span>, <span class=\"mono\">sensitive</span>, <span class=\"mono\">critical</span>, <span class=\"mono\">system</span>, <span class=\"mono\">restricted</span>) or one attribute (<span class=\"mono\">at.mail</span>) the letters <span class=\"mono\">r</span> read, <span class=\"mono\">w</span> write, <span class=\"mono\">s</span> search and <span class=\"mono\">c</span> compare, after <span class=\"mono\">grant:</span> or <span class=\"mono\">deny:</span>. An owner value is a subject alone.</p>",
    },
    Topic {
        key: "dsmonitor",
        title: "Directory server monitor",
        body: "<p>What the running instance has done since it started, as <span class=\"mono\">cn=monitor</span> shows it: its connections and its operations by kind.</p>",
    },
    Topic {
        key: "dspublish",
        title: "Directory publishing",
        body: "<p>The publishing agents copy this system's information into a directory: the users agent each user profile as an <span class=\"mono\">inetOrgPerson</span> entry, the printers agent each printer with an output queue. Each publishes below its <b>parent DN</b> on the <b>directory server</b> named, binding as the <b>bind DN</b>; blank is this system's default instance. The agents run as jobs <span class=\"mono\">QGLDPUBE</span> and <span class=\"mono\">QGLDPUBA</span> in <span class=\"mono\">QSYSWRK</span>. Changing them needs special authorities <span class=\"mono\">*ALLOBJ</span> and <span class=\"mono\">*IOSYSCFG</span>.</p>",
    },
    // SNMP.
    Topic {
        key: "snmp",
        title: "SNMP",
        body: "<p>The SNMP agent answers network managers on UDP port 161: job <span class=\"mono\">QTMSNMP</span> with the subagent <span class=\"mono\">QSNMPSA</span>, which serves the system's own MIBs, in subsystem <span class=\"mono\">QSYSWRK</span> under user <span class=\"mono\">QTCP</span>. The trap manager, job <span class=\"mono\">QTMSNMPTRP</span>, receives traps and informs on UDP port 162. The engine ID names this agent to SNMPv3 managers; the engine boots count its starts.</p>\n\
<h2>Start and End</h2>\n<p><b>Start</b> for the agent runs <span class=\"mono\">STRTCPSVR SERVER(*SNMP)</span>, and for the trap manager <span class=\"mono\">STRTRPMGR</span>; <b>End</b> runs <span class=\"mono\">ENDTCPSVR SERVER(*SNMP)</span> or <span class=\"mono\">ENDTRPMGR</span>. Ending the agent ends the trap manager too. All need special authority <span class=\"mono\">*IOSYSCFG</span>, as does every page of SNMP. A running agent reads each change of its configuration at once.</p>",
    },
    Topic {
        key: "snmpattrs",
        title: "SNMP attributes",
        body: "<p>The agent's attributes, as <span class=\"mono\">CHGSNMPA</span> sets them. The <b>system description</b>, <b>contact</b> and <b>location</b> are what managers read in the system group; <span class=\"mono\">*CNTINF</span> takes them from the contact information. <b>SNMP versions</b> says which messages the agent answers: <span class=\"mono\">*NO</span> SNMPv1 and SNMPv2c with communities, <span class=\"mono\">*YES</span> SNMPv3 users as well, <span class=\"mono\">*V3ONLY</span> users only. <b>Object access</b> is what a community set to <span class=\"mono\">*SNMPATR</span> allows. With <b>Send authentication traps</b>, a request with a wrong community or user sends a trap to the trap managers.</p>\n\
<h2>Logging and times</h2>\n<p>The logs put set and get requests and the traps sent in the journal <span class=\"mono\">QSNMP</span>. A manager's time-out is capped by the <b>maximum time-out</b>; the <b>statistics interval</b> is how often the system's counters are taken again.</p>",
    },
    Topic {
        key: "snmpcom",
        title: "SNMP communities",
        body: "<p>SNMPv1 and SNMPv2c managers name a community in each request. A community answers only the <b>managers</b> listed (an address and a mask each; none: any manager) and allows its <b>object access</b>: read, write or none, or the attributes' own with <span class=\"mono\">*SNMPATR</span>. The shipped community <span class=\"mono\">public</span> reads from anywhere; remove it, or limit it, on a system others can reach. A community that writes should name its managers. The name is kept as typed; <b>Translate to ASCII</b> is how managers send it. Adding, changing and removing run <span class=\"mono\">ADDCOMSNMP</span>, <span class=\"mono\">CHGCOMSNMP</span> and <span class=\"mono\">RMVCOMSNMP</span>.</p>",
    },
    Topic {
        key: "snmpusr",
        title: "SNMPv3 users",
        body: "<p>SNMPv3 managers sign each request as a user. The <b>authentication protocol</b> proves the request came from the user and was not changed; the <b>privacy protocol</b> encrypts it. Both keys are made from the passwords given here and this agent's engine ID, and are kept sealed by the system; they are never shown. Leave a password blank on a change to keep its key. What a user may read, write or be sent is in the VACM rules. Adding, changing and removing run <span class=\"mono\">ADDUSRSNMP</span>, <span class=\"mono\">CHGUSRSNMP</span> and <span class=\"mono\">RMVUSRSNMP</span>; SNMPv3 users are answered only when the attributes allow SNMPv3.</p>",
    },
    Topic {
        key: "snmpvacm",
        title: "SNMP VACM rules",
        body: "<p>The view-based access control rules say what SNMPv3 users may see. A rule <b>includes</b> or <b>excludes</b> the <b>objects</b> (object identifiers and the subtrees under them, or names for the common groups: <span class=\"mono\">*SYSTEM</span>, <span class=\"mono\">*IFCTBL</span>, <span class=\"mono\">*IP</span>, <span class=\"mono\">*TCP</span>, <span class=\"mono\">*UDP</span>, <span class=\"mono\">*HOSTRSC</span> and others) for its <b>users</b>, in its <b>views</b>: read for gets, write for sets, notify for the traps a user is sent. A user no rule names sees nothing. The rules run <span class=\"mono\">ADDVACSNMP</span>, <span class=\"mono\">CHGVACSNMP</span> and <span class=\"mono\">RMVVACSNMP</span>.</p>",
    },
    Topic {
        key: "snmptrap",
        title: "SNMP trap managers",
        body: "<p>The managers the agent sends its traps to: an address and a mask, and either a community for SNMPv1 traps or an SNMPv3 user for SNMPv3 traps and informs (an inform is sent again until the manager answers). The <b>trap manager on this system</b> receives traps sent here: it can start with the agent, forward what it receives to the managers listed, receive SNMPv3 traps as a user and take informs at an address. Every change here is <span class=\"mono\">CHGSNMPA</span> with the whole list.</p>",
    },
    // Performance.
    Topic {
        key: "perfsys",
        title: "System activity",
        body: "<p>The processor's use by job and the storage pools' paging, measured from your previous display of the page. A job's bar spans 0 to 20 % CPU. Choose an interval and press <b>Apply</b> to reload the page by itself.</p>",
    },
    Topic {
        key: "perfdisk",
        title: "Disk activity",
        body: "<p>Each disk unit's requests and transfer rates, measured from your previous display of the page. A unit busy 70 % or more is red and named under the table.</p>",
    },
];

/// The title and body of `key`; an unknown key gives the contents.
pub fn topic(key: &str) -> (String, String) {
    if let Some(t) = TOPICS.iter().find(|t| t.key == key) {
        return (t.title.to_string(), t.body.to_string());
    }
    let mut body = String::from("<p>Help is available for these pages:</p>\n<ul>\n");
    for t in TOPICS {
        let _ = writeln!(
            body,
            "<li><a href=\"{}\">{}</a></li>",
            esc(&crate::PRODUCT.help(t.key)),
            esc(t.title)
        );
    }
    body.push_str("</ul>");
    ("Contents".into(), body)
}
