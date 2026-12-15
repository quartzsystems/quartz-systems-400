// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The C-style procedures the runtime provides under IBM's service
//! program names: sockets (`QSOSRV1`), the resolver (`QSOSRV2`), the
//! descriptor and IFS calls (`QP0LLIB1`, `QP0LLIB2`, `QP0LLIB3`),
//! `errno` (`QC2UTIL1`), C's `perror`, `rename` and `sscanf` (`QC2IO`), the
//! C runtime calls of `crt` in `sysapi` (`QC2UTIL1`, `QC2UTIL2`,
//! `QTQICONV`, `QC2IFS`), the SQL CLI (`QSQCLI`), the LDAP client (`QGLDCLNT`), the SNMP manager and DPI APIs (`QTOMEAPI`, `QTOSSAPI`) and the MI built-in `_CIPHER`. An import of one is a `*SYSTEM` import like `QLEAWI`'s;
//! `DSPPGM` names the service program IBM binds it from. Names are
//! matched without regard to case: the RPG compiler upper-cases every
//! `EXTPROC` name, C-style headers spell them in lower case.

/// Export name (as IBM spells it) and the service program.
pub const SYSTEM_SRVPGM_PROCS: &[(&str, &str)] = &[
    // QSOSRV1: the socket calls, BSD 4.3 names and the 4.4 (`_XOPEN_SOURCE`) forms.
    ("socket", "QSOSRV1"),
    ("socketpair", "QSOSRV1"),
    ("bind", "QSOSRV1"),
    ("Rbind", "QSOSRV1"),
    ("listen", "QSOSRV1"),
    ("accept", "QSOSRV1"),
    ("accept_and_recv", "QSOSRV1"),
    ("connect", "QSOSRV1"),
    ("send", "QSOSRV1"),
    ("sendto", "QSOSRV1"),
    ("sendmsg", "QSOSRV1"),
    ("recv", "QSOSRV1"),
    ("recvfrom", "QSOSRV1"),
    ("recvmsg", "QSOSRV1"),
    ("shutdown", "QSOSRV1"),
    ("getsockopt", "QSOSRV1"),
    ("setsockopt", "QSOSRV1"),
    ("getsockname", "QSOSRV1"),
    ("getpeername", "QSOSRV1"),
    ("poll", "QSOSRV1"),
    ("givedescriptor", "QSOSRV1"),
    ("takedescriptor", "QSOSRV1"),
    ("gethostname", "QSOSRV1"),
    ("qso_socket98", "QSOSRV1"),
    ("qso_socketpair98", "QSOSRV1"),
    ("qso_bind98", "QSOSRV1"),
    ("qso_Rbind98", "QSOSRV1"),
    ("qso_listen98", "QSOSRV1"),
    ("qso_accept98", "QSOSRV1"),
    ("qso_accept_and_recv98", "QSOSRV1"),
    ("qso_connect98", "QSOSRV1"),
    ("qso_send98", "QSOSRV1"),
    ("qso_sendto98", "QSOSRV1"),
    ("qso_sendmsg98", "QSOSRV1"),
    ("qso_recv98", "QSOSRV1"),
    ("qso_recvfrom98", "QSOSRV1"),
    ("qso_recvmsg98", "QSOSRV1"),
    ("qso_shutdown98", "QSOSRV1"),
    ("qso_getsockopt98", "QSOSRV1"),
    ("qso_setsockopt98", "QSOSRV1"),
    ("qso_getsockname98", "QSOSRV1"),
    ("qso_getpeername98", "QSOSRV1"),
    // Macros in IBM's <netinet/in.h>; exported here so prototypes bind.
    ("htonl", "QSOSRV1"),
    ("htons", "QSOSRV1"),
    ("ntohl", "QSOSRV1"),
    ("ntohs", "QSOSRV1"),
    // QSOSRV2: addresses and the resolver.
    ("inet_addr", "QSOSRV2"),
    ("inet_ntoa", "QSOSRV2"),
    ("inet_ntoa_r", "QSOSRV2"),
    ("inet_pton", "QSOSRV2"),
    ("inet_ntop", "QSOSRV2"),
    ("gethostbyname", "QSOSRV2"),
    ("gethostbyname_r", "QSOSRV2"),
    ("gethostbyaddr", "QSOSRV2"),
    ("gethostbyaddr_r", "QSOSRV2"),
    ("getaddrinfo", "QSOSRV2"),
    ("freeaddrinfo", "QSOSRV2"),
    ("getnameinfo", "QSOSRV2"),
    ("gai_strerror", "QSOSRV2"),
    ("res_init", "QSOSRV2"),
    ("res_query", "QSOSRV2"),
    ("res_search", "QSOSRV2"),
    ("res_close", "QSOSRV2"),
    ("getservbyname", "QSOSRV2"),
    ("getservbyport", "QSOSRV2"),
    ("hstrerror", "QSOSRV2"),
    ("__h_errno", "QSOSRV2"),
    ("qso_inet_addr98", "QSOSRV2"),
    ("qso_gethostbyname98", "QSOSRV2"),
    ("qso_gethostbyname_r98", "QSOSRV2"),
    ("qso_gethostbyaddr98", "QSOSRV2"),
    ("qso_gethostbyaddr_r98", "QSOSRV2"),
    ("qso_getaddrinfo98", "QSOSRV2"),
    ("qso_getnameinfo98", "QSOSRV2"),
    ("qso_getservbyname98", "QSOSRV2"),
    ("qso_getservbyport98", "QSOSRV2"),
    // QP0LLIB1: descriptor calls sockets and IFS files share.
    ("read", "QP0LLIB1"),
    ("write", "QP0LLIB1"),
    ("readv", "QP0LLIB1"),
    ("writev", "QP0LLIB1"),
    ("close", "QP0LLIB1"),
    ("select", "QP0LLIB1"),
    ("fcntl", "QP0LLIB1"),
    ("ioctl", "QP0LLIB1"),
    ("dup", "QP0LLIB1"),
    ("dup2", "QP0LLIB1"),
    // QP0LLIB1: the IFS calls on paths and open files, and the NLS forms
    // (`QlgOpen`, `QlgUnlink` are the header's names for `Qp0lOpen`, `Qp0lUnlink`).
    ("open", "QP0LLIB1"),
    ("open64", "QP0LLIB1"),
    ("openat", "QP0LLIB1"),
    ("creat", "QP0LLIB1"),
    ("creat64", "QP0LLIB1"),
    ("pread", "QP0LLIB1"),
    ("pread64", "QP0LLIB1"),
    ("pwrite", "QP0LLIB1"),
    ("pwrite64", "QP0LLIB1"),
    ("lseek", "QP0LLIB1"),
    ("lseek64", "QP0LLIB1"),
    ("fsync", "QP0LLIB1"),
    ("ftruncate", "QP0LLIB1"),
    ("ftruncate64", "QP0LLIB1"),
    ("fstat", "QP0LLIB1"),
    ("fstat64", "QP0LLIB1"),
    ("fchmod", "QP0LLIB1"),
    ("fchown", "QP0LLIB1"),
    ("fchdir", "QP0LLIB1"),
    ("fpathconf", "QP0LLIB1"),
    ("fstatvfs", "QP0LLIB1"),
    ("fstatvfs64", "QP0LLIB1"),
    ("stat", "QP0LLIB1"),
    ("stat64", "QP0LLIB1"),
    ("lstat", "QP0LLIB1"),
    ("lstat64", "QP0LLIB1"),
    ("access", "QP0LLIB1"),
    ("chmod", "QP0LLIB1"),
    ("chown", "QP0LLIB1"),
    ("lchown", "QP0LLIB1"),
    ("link", "QP0LLIB1"),
    ("unlink", "QP0LLIB1"),
    ("Qp0lRenameKeep", "QP0LLIB1"),
    ("Qp0lRenameUnlink", "QP0LLIB1"),
    ("symlink", "QP0LLIB1"),
    ("readlink", "QP0LLIB1"),
    ("mkdir", "QP0LLIB1"),
    ("mkfifo", "QP0LLIB1"),
    ("rmdir", "QP0LLIB1"),
    ("chdir", "QP0LLIB1"),
    ("utime", "QP0LLIB1"),
    ("umask", "QP0LLIB1"),
    ("pathconf", "QP0LLIB1"),
    ("statvfs", "QP0LLIB1"),
    ("statvfs64", "QP0LLIB1"),
    ("opendir", "QP0LLIB1"),
    ("readdir", "QP0LLIB1"),
    ("readdir_r", "QP0LLIB1"),
    ("rewinddir", "QP0LLIB1"),
    ("closedir", "QP0LLIB1"),
    ("QlgOpendir", "QP0LLIB1"),
    ("QlgReaddir", "QP0LLIB1"),
    ("QlgReaddir_r", "QP0LLIB1"),
    ("Qp0lOpen", "QP0LLIB1"),
    ("QlgOpen", "QP0LLIB1"),
    ("QlgOpen64", "QP0LLIB1"),
    ("QlgCreat", "QP0LLIB1"),
    ("QlgCreat64", "QP0LLIB1"),
    ("QlgStat", "QP0LLIB1"),
    ("QlgStat64", "QP0LLIB1"),
    ("QlgLstat", "QP0LLIB1"),
    ("QlgLstat64", "QP0LLIB1"),
    ("QlgAccess", "QP0LLIB1"),
    ("QlgChdir", "QP0LLIB1"),
    ("QlgChmod", "QP0LLIB1"),
    ("QlgChown", "QP0LLIB1"),
    ("QlgLchown", "QP0LLIB1"),
    ("QlgLink", "QP0LLIB1"),
    ("QlgSymlink", "QP0LLIB1"),
    ("QlgMkdir", "QP0LLIB1"),
    ("QlgMkfifo", "QP0LLIB1"),
    ("QlgRmdir", "QP0LLIB1"),
    ("Qp0lUnlink", "QP0LLIB1"),
    ("QlgUnlink", "QP0LLIB1"),
    ("QlgRenameKeep", "QP0LLIB1"),
    ("QlgRenameUnlink", "QP0LLIB1"),
    ("QlgReadlink", "QP0LLIB1"),
    ("QlgPathconf", "QP0LLIB1"),
    ("QlgStatvfs", "QP0LLIB1"),
    ("QlgStatvfs64", "QP0LLIB1"),
    ("QlgUtime", "QP0LLIB1"),
    // QP0LLIB2: the current directory, attributes, path services.
    ("getcwd", "QP0LLIB2"),
    ("QlgGetcwd", "QP0LLIB2"),
    ("Qp0lGetAttr", "QP0LLIB2"),
    ("QlgGetAttr", "QP0LLIB2"),
    ("Qp0lCvtPathToQSYSObjName", "QP0LLIB2"),
    ("QlgCvtPathToQSYSObjName", "QP0LLIB2"),
    ("Qp0lProcessSubtree", "QP0LLIB2"),
    ("QlgProcessSubtree", "QP0LLIB2"),
    ("Qp0lGetPathFromFileID", "QP0LLIB2"),
    ("QlgGetPathFromFileID", "QP0LLIB2"),
    // QP0LLIB3.
    ("Qp0lSetAttr", "QP0LLIB3"),
    ("QlgSetAttr", "QP0LLIB3"),
    // QC2UTIL1: errno.
    ("__errno", "QC2UTIL1"),
    ("strerror", "QC2UTIL1"),
    // QC2IO: the C library's own (not in the captured exports).
    ("perror", "QC2IO"),
    ("rename", "QC2IO"),
    // QTMMSNDM: Send MIME Mail (no capture: docs/NET_OPEN_QUESTIONS.md).
    ("QtmmSendMail", "QTMMSNDM"),
    // QTOCNETSTS: the neighbour lists (apis.txt, netdiag).
    ("QtocLstPhyIfcARPTbl", "QTOCNETSTS"),
    ("QtocLstNeighborTbl", "QTOCNETSTS"),
    ("QtocRmvARPTblE", "QTOCNETSTS"),
    // Environment variables (QP0ZCPA job level, QP0ZSYSE system level).
    ("getenv", "QP0ZCPA"),
    ("putenv", "QP0ZCPA"),
    ("Qp0zGetEnv", "QP0ZCPA"),
    ("Qp0zPutEnv", "QP0ZCPA"),
    ("Qp0zDltEnv", "QP0ZCPA"),
    ("Qp0zGetAllSysEnv", "QP0ZSYSE"),
    ("Qp0zGetSysEnv", "QP0ZSYSE"),
    ("Qp0zPutSysEnv", "QP0ZSYSE"),
    ("Qp0zDltSysEnv", "QP0ZSYSE"),
    // QP0ZSPWN: child jobs; QP0SSRV1 signals; QP0WSRV1 process IDs.
    ("spawn", "QP0ZSPWN"),
    ("spawnp", "QP0ZSPWN"),
    ("Qp0zSpawn", "QP0ZSPWN"),
    ("Qp0zSpawnp", "QP0ZSPWN"),
    ("waitpid", "QP0ZSPWN"),
    ("wait", "QP0ZSPWN"),
    ("Qp0zWaitpid", "QP0ZSPWN"),
    ("Qp0zWait", "QP0ZSPWN"),
    ("kill", "QP0SSRV1"),
    ("getpid", "QP0WSRV1"),
    ("getppid", "QP0WSRV1"),
    // QP2USER: PASE.
    ("Qp2RunPase", "QP2USER"),
    ("sscanf", "QC2IO"),
    // QC2UTIL2 and QC2UTIL1: memory, strings, numbers, hex.
    ("memcpy", "QC2UTIL2"),
    ("memmove", "QC2UTIL2"),
    ("memset", "QC2UTIL2"),
    ("memchr", "QC2UTIL2"),
    ("memcmp", "QC2UTIL2"),
    ("strlen", "QC2UTIL2"),
    ("strtok", "QC2UTIL1"),
    ("atoi", "QC2UTIL1"),
    ("atoll", "QC2UTIL1"),
    ("cvthc", "QC2UTIL1"),
    ("cvtch", "QC2UTIL1"),
    // QTQICONV: code conversion.
    ("QtqIconvOpen", "QTQICONV"),
    ("iconv_open", "QTQICONV"),
    ("iconv", "QTQICONV"),
    ("iconv_close", "QTQICONV"),
    // QC2IFS: tmpnam on the IFS.
    ("_C_IFS_tmpnam", "QC2IFS"),
    // QSQCLI: the SQL call level interface (`sqlcli`).
    ("SQLAllocEnv", "QSQCLI"),
    ("SQLAllocConnect", "QSQCLI"),
    ("SQLAllocStmt", "QSQCLI"),
    ("SQLAllocHandle", "QSQCLI"),
    ("SQLFreeEnv", "QSQCLI"),
    ("SQLFreeConnect", "QSQCLI"),
    ("SQLFreeStmt", "QSQCLI"),
    ("SQLFreeHandle", "QSQCLI"),
    ("SQLSetEnvAttr", "QSQCLI"),
    ("SQLGetEnvAttr", "QSQCLI"),
    ("SQLSetConnectAttr", "QSQCLI"),
    ("SQLGetConnectAttr", "QSQCLI"),
    ("SQLSetConnectOption", "QSQCLI"),
    ("SQLSetStmtAttr", "QSQCLI"),
    ("SQLGetStmtAttr", "QSQCLI"),
    ("SQLConnect", "QSQCLI"),
    ("SQLDisconnect", "QSQCLI"),
    ("SQLPrepare", "QSQCLI"),
    ("SQLExecute", "QSQCLI"),
    ("SQLExecDirect", "QSQCLI"),
    ("SQLNumParams", "QSQCLI"),
    ("SQLNumResultCols", "QSQCLI"),
    ("SQLDescribeParam", "QSQCLI"),
    ("SQLBindParam", "QSQCLI"),
    ("SQLBindParameter", "QSQCLI"),
    ("SQLDescribeCol", "QSQCLI"),
    ("SQLBindCol", "QSQCLI"),
    ("SQLFetch", "QSQCLI"),
    ("SQLFetchScroll", "QSQCLI"),
    ("SQLGetData", "QSQCLI"),
    ("SQLRowCount", "QSQCLI"),
    ("SQLCloseCursor", "QSQCLI"),
    ("SQLError", "QSQCLI"),
    ("SQLGetDiagRec", "QSQCLI"),
    ("SQLGetDiagField", "QSQCLI"),
    ("SQLEndTran", "QSQCLI"),
    ("SQLTransact", "QSQCLI"),
    ("SQLTables", "QSQCLI"),
    ("SQLColumns", "QSQCLI"),
    ("SQLPrimaryKeys", "QSQCLI"),
    // An MI built-in; no service program exports it.
    ("_CIPHER", "QSYS"),
];

/// `QGLDCLNT`'s procedures, the LDAP client (`runtime/ldapclnt`; its tests
/// keep this list and its procedures the same).
pub const LDAP_CLIENT_PROCS: &[&str] = &[
    "ber_alloc_t",
    "ber_bvdup",
    "ber_bvecfree",
    "ber_bvfree",
    "ber_first_element",
    "ber_flatten",
    "ber_free",
    "ber_get_tag",
    "ber_init",
    "ber_init2",
    "ber_next_element",
    "ber_peek_tag",
    "ber_printf",
    "ber_scanf",
    "ber_skip_element",
    "ber_skip_tag",
    "ldap_abandon",
    "ldap_abandon_ext",
    "ldap_add",
    "ldap_add_control",
    "ldap_add_ext",
    "ldap_add_ext_s",
    "ldap_add_s",
    "ldap_app_ssl_client_init_np",
    "ldap_app_ssl_init_np",
    "ldap_app_ssl_start_np",
    "ldap_ber_free",
    "ldap_bind",
    "ldap_bind_s",
    "ldap_char_size",
    "ldap_compare",
    "ldap_compare_ext",
    "ldap_compare_ext_s",
    "ldap_compare_s",
    "ldap_control_free",
    "ldap_controls_free",
    "ldap_copy_controls",
    "ldap_count_attributes",
    "ldap_count_entries",
    "ldap_count_messages",
    "ldap_count_references",
    "ldap_count_values",
    "ldap_count_values_len",
    "ldap_create_abort_transaction_request",
    "ldap_create_account_status_request",
    "ldap_create_assertion_control",
    "ldap_create_chaining_audit_control",
    "ldap_create_commit_transaction_request",
    "ldap_create_control",
    "ldap_create_effective_pwdpolicy_request",
    "ldap_create_get_file_request",
    "ldap_create_group_control",
    "ldap_create_group_control_from_list",
    "ldap_create_group_eval_request",
    "ldap_create_limit_num_values_control",
    "ldap_create_locate_entry_request",
    "ldap_create_modify_groups_only_control",
    "ldap_create_omit_group_referential_integrity_control",
    "ldap_create_online_backup_request",
    "ldap_create_page_control",
    "ldap_create_password_policy_bind_finalize_request",
    "ldap_create_password_policy_bind_init_request",
    "ldap_create_persistentsearch_control",
    "ldap_create_prepare_transaction_request",
    "ldap_create_proxyauth_control",
    "ldap_create_resume_role_request",
    "ldap_create_return_deleted_objects_control",
    "ldap_create_sort_control",
    "ldap_create_sort_keylist",
    "ldap_create_transaction_control",
    "ldap_create_user_type_request",
    "ldap_create_vlv_control",
    "ldap_default_dn_get",
    "ldap_default_dn_set",
    "ldap_delete",
    "ldap_delete_ext",
    "ldap_delete_ext_s",
    "ldap_delete_s",
    "ldap_dn2ufn",
    "ldap_end_transaction",
    "ldap_end_transaction_s",
    "ldap_enetwork_domain_get",
    "ldap_enetwork_domain_set",
    "ldap_err2string",
    "ldap_explode_dn",
    "ldap_explode_dn_utf8",
    "ldap_explode_dns",
    "ldap_explode_rdn",
    "ldap_explode_rdn_utf8",
    "ldap_extended_operation",
    "ldap_extended_operation_s",
    "ldap_first_attribute",
    "ldap_first_entry",
    "ldap_first_message",
    "ldap_first_reference",
    "ldap_free_friendlymap",
    "ldap_free_limit_num_values_response",
    "ldap_free_sort_keylist",
    "ldap_free_urldesc",
    "ldap_friendly_name",
    "ldap_get_bind_controls",
    "ldap_get_dn",
    "ldap_get_entry_controls",
    "ldap_get_entry_controls_np",
    "ldap_get_errno",
    "ldap_get_exterror",
    "ldap_get_iconv_local_codepage",
    "ldap_get_lderrno",
    "ldap_get_locale",
    "ldap_get_option",
    "ldap_get_tran_id",
    "ldap_get_values",
    "ldap_get_values_len",
    "ldap_init",
    "ldap_insert_control",
    "ldap_is_ldap_url",
    "ldap_is_ldap_url_utf8",
    "ldap_krb_cc_destroy",
    "ldap_krb_ctx_destroy",
    "ldap_krb_init_tkt",
    "ldap_memfree",
    "ldap_merge_control_lists",
    "ldap_modify",
    "ldap_modify_ext",
    "ldap_modify_ext_s",
    "ldap_modify_s",
    "ldap_modrdn",
    "ldap_modrdn_s",
    "ldap_mods_free",
    "ldap_msgfree",
    "ldap_msgid",
    "ldap_msgtype",
    "ldap_next_attribute",
    "ldap_next_entry",
    "ldap_next_message",
    "ldap_next_reference",
    "ldap_open",
    "ldap_parse_effective_pwdpolicy_response",
    "ldap_parse_entrychange_control",
    "ldap_parse_extended_result",
    "ldap_parse_extended_result_w_controls",
    "ldap_parse_limit_num_values_response",
    "ldap_parse_page_control",
    "ldap_parse_pwdpolicy_response",
    "ldap_parse_reference",
    "ldap_parse_reference_np",
    "ldap_parse_result",
    "ldap_parse_sasl_bind_result",
    "ldap_parse_sort_control",
    "ldap_parse_vlv_control",
    "ldap_password_get",
    "ldap_password_set",
    "ldap_perror",
    "ldap_plugin_pblock_free",
    "ldap_plugin_pblock_get",
    "ldap_plugin_pblock_set",
    "ldap_plugin_sasl_bind_s",
    "ldap_prepare_transaction",
    "ldap_prepare_transaction_s",
    "ldap_proxy_dn_prefix",
    "ldap_proxy_dn_prefix_utf8",
    "ldap_pwdpolicy_err2string",
    "ldap_remove_control",
    "ldap_rename",
    "ldap_rename_s",
    "ldap_result",
    "ldap_result2error",
    "ldap_sasl_bind",
    "ldap_sasl_bind_s",
    "ldap_search",
    "ldap_search_ext",
    "ldap_search_ext_s",
    "ldap_search_s",
    "ldap_search_st",
    "ldap_server_conf_save",
    "ldap_server_free_list",
    "ldap_server_locate",
    "ldap_set_cipher",
    "ldap_set_iconv_local_charset",
    "ldap_set_iconv_local_codepage",
    "ldap_set_lderrno",
    "ldap_set_locale",
    "ldap_set_option",
    "ldap_set_rebind_proc",
    "ldap_simple_bind",
    "ldap_simple_bind_s",
    "ldap_ssl_client_init",
    "ldap_ssl_environment_init",
    "ldap_ssl_init",
    "ldap_ssl_pkcs11_client_init",
    "ldap_ssl_pkcs11_environment_init",
    "ldap_ssl_set_fips_mode_np",
    "ldap_ssl_start",
    "ldap_start_tls_app_np",
    "ldap_start_tls_s_np",
    "ldap_start_transaction",
    "ldap_start_transaction_s",
    "ldap_stop_tls_s_np",
    "ldap_unbind",
    "ldap_unbind_ext",
    "ldap_unbind_s",
    "ldap_url_parse",
    "ldap_url_parse_internal",
    "ldap_url_parse_utf8",
    "ldap_url_search",
    "ldap_url_search_s",
    "ldap_url_search_st",
    "ldap_value_free",
    "ldap_value_free_len",
    "ldap_version",
    "ldap_xlate_local_to_unicode",
    "ldap_xlate_local_to_utf8",
    "ldap_xlate_local_to_utf8_wrp",
    "ldap_xlate_unicode_to_local",
    "ldap_xlate_utf8_to_local",
];

/// The SNMP manager API's procedures (`QTOMEAPI`) and the refused DPI
/// subagent API's (`QTOSSAPI`) (`runtime/snmpmgr`; its tests keep this
/// list and its procedures the same).
pub const SNMP_PROCS: &[(&str, &str)] = &[
    ("snmpGet", "QTOMEAPI"),
    ("snmpGetnext", "QTOMEAPI"),
    ("snmpSet", "QTOMEAPI"),
    ("snmpDiscover_v3", "QTOMEAPI"),
    ("snmpFreeAuthCB_v3", "QTOMEAPI"),
    ("snmpGet_v3", "QTOMEAPI"),
    ("snmpGetbulk_v3", "QTOMEAPI"),
    ("snmpGetnext_v3", "QTOMEAPI"),
    ("snmpSet_v3", "QTOMEAPI"),
    ("snmpSetContext_v3", "QTOMEAPI"),
    ("connectSNMP", "QTOSSAPI"),
    ("disconnectSNMP", "QTOSSAPI"),
    ("receiveDPIpacket", "QTOSSAPI"),
    ("sendDPIpacket", "QTOSSAPI"),
    ("waitDPIpacket", "QTOSSAPI"),
    ("mkDPIayt", "QTOSSAPI"),
    ("mkDPIclose", "QTOSSAPI"),
    ("mkDPIopen", "QTOSSAPI"),
    ("mkDPIregister", "QTOSSAPI"),
    ("mkDPIresponse", "QTOSSAPI"),
    ("mkDPIset", "QTOSSAPI"),
    ("mkDPItrap", "QTOSSAPI"),
    ("mkDPIunregister", "QTOSSAPI"),
    ("pDPIpacket", "QTOSSAPI"),
    ("debugDPI", "QTOSSAPI"),
    ("fDPIparse", "QTOSSAPI"),
    ("fDPIset", "QTOSSAPI"),
];

/// Names of the table no captured export list has: `#pragma map`
/// names a header gives another export (`QlgOpen` is `Qp0lOpen`), C
/// library calls of service programs not captured, and `openat`, which
/// IBM i does not have.
pub const NOT_EXPORTED: &[&str] = &[
    "openat",
    "QlgOpen",
    "QlgUnlink",
    "QlgGetAttr",
    "QlgSetAttr",
    "QlgProcessSubtree",
    "QlgCvtPathToQSYSObjName",
    "perror",
    "rename",
    "sscanf",
    "_CIPHER",
    "htonl",
    "htons",
    "ntohl",
    "ntohs",
    "QtmmSendMail",
];

/// The service program a `*SYSTEM` import is shown under: `QLEAWI` for
/// the runtime's own procedures, the RPG runtime's for `_QRNX_`, the
/// table above for the C-style ones; `None` for a name no table has.
#[must_use]
pub fn system_srvpgm(name: &str) -> Option<&'static str> {
    if super::SYSTEM_PROCS.contains(&name) {
        return Some("QLEAWI");
    }
    if name.starts_with(super::RPG_RUNTIME_PREFIX) {
        return Some("QRNXIE");
    }
    if LDAP_CLIENT_PROCS
        .iter()
        .any(|n| n.eq_ignore_ascii_case(name))
    {
        return Some("QGLDCLNT");
    }
    if let Some((_, s)) = SNMP_PROCS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
    {
        return Some(s);
    }
    SYSTEM_SRVPGM_PROCS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, s)| *s)
}

/// Whether a name is a C-style system procedure of the tables.
#[must_use]
pub fn is_system_srvpgm_proc(name: &str) -> bool {
    SYSTEM_SRVPGM_PROCS
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case(name))
        || LDAP_CLIENT_PROCS
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
        || SNMP_PROCS.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_found_in_any_case() {
        let mut seen = std::collections::HashSet::new();
        for (n, s) in SYSTEM_SRVPGM_PROCS {
            assert!(seen.insert(n.to_ascii_uppercase()), "{n} twice");
            assert!(s.starts_with('Q'));
        }
        assert_eq!(system_srvpgm("SOCKET"), Some("QSOSRV1"));
        assert_eq!(system_srvpgm("socket"), Some("QSOSRV1"));
        assert_eq!(system_srvpgm("__ERRNO"), Some("QC2UTIL1"));
        assert_eq!(system_srvpgm("CEEDAYS"), Some("QLEAWI"));
        assert_eq!(system_srvpgm("_QRNX_SQRT"), Some("QRNXIE"));
        assert_eq!(system_srvpgm("NOSUCH"), None);
        assert!(is_system_srvpgm_proc("GETADDRINFO"));
        assert_eq!(system_srvpgm("QP0LGETATTR"), Some("QP0LLIB2"));
        assert_eq!(system_srvpgm("Qp0lSetAttr"), Some("QP0LLIB3"));
    }

    /// Every name is exported by the service program the table says,
    /// as the oracle's capture lists them, but for the few known not to be.
    #[test]
    fn the_oracle_exports_agree() {
        let text = include_str!("../../../../tools/conformance/oracle/srvpgm/exports.txt");
        let exports: std::collections::HashSet<(&str, &str)> = text
            .lines()
            .filter_map(|l| {
                let mut c = l.split('|');
                Some((c.next()?, c.next()?))
            })
            .collect();
        // QTOCNETSTS's exports at V7R5M0 (library|program|export|type).
        let netdiag = include_str!("../../../../tools/conformance/oracle/netdiag/apis.txt");
        let exports: std::collections::HashSet<(&str, &str)> = exports
            .into_iter()
            .chain(netdiag.lines().filter_map(|l| {
                let mut c = l.split('|');
                let (_, s, n, k) = (c.next()?, c.next()?, c.next()?, c.next()?);
                (k == "*PROCEXP").then_some((s, n))
            }))
            .collect();
        for (n, s) in SYSTEM_SRVPGM_PROCS {
            if NOT_EXPORTED.contains(n) {
                continue;
            }
            assert!(exports.contains(&(*s, *n)), "{s} does not export {n}");
        }
    }
}
