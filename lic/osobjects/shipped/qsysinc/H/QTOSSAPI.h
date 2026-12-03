/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work */
/* is licensed under the terms of the MIT license which can be found in */
/* the root directory of this project.                                  */
/*                                                                      */
/* QTOSSAPI: the SNMP DPI subagent interface (service program QTOSSAPI). */
/* QS/400's agent takes no DPI subagents: every function is refused.    */
/* connectSNMP and the other int functions return snmpsa_RC_noagent,    */
/* the mkDPI functions and pDPIpacket return NULL, and debugDPI,        */
/* fDPIparse and fDPIset have nothing to act on. See docs/SNMP.md       */
/* section 15. Structures use 16-byte pointers (datamodel P128).        */

#ifndef QS400_QTOSSAPI_H
#define QS400_QTOSSAPI_H

#if (__OS400_TGTVRM__ >= 510)
#pragma datamodel(P128)

#ifndef SNMP_DPI_BUFSIZE
#define SNMP_DPI_BUFSIZE    32768
#endif

/* Packet types. */
#define SNMP_DPI_GET            1
#define SNMP_DPI_GETNEXT        2
#define SNMP_DPI_SET            3
#define SNMP_DPI_TRAP           4
#define SNMP_DPI_RESPONSE       5
#define SNMP_DPI_REGISTER       6
#define SNMP_DPI_UNREGISTER     7
#define SNMP_DPI_OPEN           8
#define SNMP_DPI_CLOSE          9
#define SNMP_DPI_COMMIT        10
#define SNMP_DPI_UNDO          11
#define SNMP_DPI_GETBULK       12
#define SNMP_DPI_TRAPV2        13
#define SNMP_DPI_INFORM        14
#define SNMP_DPI_ARE_YOU_THERE 15

/* DPI version 2 release 0. */
#define SNMP_DPI_PROTOCOL   2
#ifndef SNMP_DPI_VERSION
#define SNMP_DPI_VERSION    2
#endif
#ifndef SNMP_DPI_RELEASE
#define SNMP_DPI_RELEASE    0
#endif

/* Value types. */
#define SNMP_TYPE_MASK              0x7f
#define SNMP_TYPE_Integer32         (128|1)
#define SNMP_TYPE_OCTET_STRING      2
#define SNMP_TYPE_OBJECT_IDENTIFIER 3
#define SNMP_TYPE_NULL              4
#define SNMP_TYPE_IpAddress         5
#define SNMP_TYPE_Counter32         (128|6)
#define SNMP_TYPE_Gauge32           (128|7)
#define SNMP_TYPE_TimeTicks         (128|8)
#define SNMP_TYPE_DisplayString     9
#define SNMP_TYPE_BIT_STRING        10
#define SNMP_TYPE_NsapAddress       11
#define SNMP_TYPE_UInteger32        (128|12)
#define SNMP_TYPE_Counter64         13
#define SNMP_TYPE_Opaque            14
#define SNMP_TYPE_noSuchObject      15
#define SNMP_TYPE_noSuchInstance    16
#define SNMP_TYPE_endOfMibView      17

/* A response's error codes. */
#ifndef snmp_baseH
#define SNMP_ERROR_noError             0
#define SNMP_ERROR_tooBig              1
#define SNMP_ERROR_noSuchName          2
#define SNMP_ERROR_badValue            3
#define SNMP_ERROR_readOnly            4
#define SNMP_ERROR_genErr              5
#define SNMP_ERROR_noAccess            6
#define SNMP_ERROR_wrongType           7
#define SNMP_ERROR_wrongLength         8
#define SNMP_ERROR_wrongEncoding       9
#define SNMP_ERROR_wrongValue          10
#define SNMP_ERROR_noCreation          11
#define SNMP_ERROR_inconsistentValue   12
#define SNMP_ERROR_resourceUnavailable 13
#define SNMP_ERROR_commitFailed        14
#define SNMP_ERROR_undoFailed          15
#define SNMP_ERROR_authorizationError  16
#define SNMP_ERROR_notWritable         17
#define SNMP_ERROR_inconsistentName    18
#endif

#define SNMP_ERROR_DPI_noError                             0
#define SNMP_ERROR_DPI_otherError                        101
#define SNMP_ERROR_DPI_notFound                          102
#define SNMP_ERROR_DPI_alreadyRegistered                 103
#define SNMP_ERROR_DPI_higherPriorityRegistered          104
#define SNMP_ERROR_DPI_mustOpenFirst                     105
#define SNMP_ERROR_DPI_notAuthorized                     106
#define SNMP_ERROR_DPI_viewSelectionNotSupported         107
#define SNMP_ERROR_DPI_getBulkSelectionNotSupported      108
#define SNMP_ERROR_DPI_duplicateSubAgentIdentifier       109
#define SNMP_ERROR_DPI_invalidDisplayString              110
#define SNMP_ERROR_DPI_characterSetSelectionNotSupported 111

/* Unregister reasons. */
#define SNMP_UNREGISTER_otherReason                1
#define SNMP_UNREGISTER_goingDown                  2
#define SNMP_UNREGISTER_justUnregister             3
#define SNMP_UNREGISTER_newRegistration            4
#define SNMP_UNREGISTER_higherPriorityRegistered   5
#define SNMP_UNREGISTER_byManager                  6
#define SNMP_UNREGISTER_timeout                    7

/* Close reasons. */
#define SNMP_CLOSE_otherReason                     1
#define SNMP_CLOSE_goingDown                       2
#define SNMP_CLOSE_unsupportedVersion              3
#define SNMP_CLOSE_protocolError                   4
#define SNMP_CLOSE_authenticationFailure           5
#define SNMP_CLOSE_byManager                       6
#define SNMP_CLOSE_timeout                         7
#define SNMP_CLOSE_openError                       8

/* What connectSNMP and the other int functions return. */
#define snmpsa_RC_ok               0
#define snmpsa_RC_err              (-1)
#define snmpsa_RC_noagent          (-2)
#define snmpsa_RC_mismatch         (-3)
#define snmpsa_RC_timedout         (-4)
#define snmpsa_RC_nonagentmsg      (-5)
#define snmpsa_RC_dqinvalid        (-6)
#define snmpsa_RC_parmerr          (-7)
#define snmpsa_RC_lengtherr        (-8)
#define snmpsa_RC_buffer           (-9)
#define snmpsa_RC_duplicate        (-10)
#define snmpsa_RC_canttrap         (-11)
#define snmpsa_RC_connectfirst     (-12)
#define snmpsa_RC_alreadyconnected (-13)
#define snmpsa_RC_sync             (-14)
#define snmpsa_RC_invalid_p        (-15)
#define snmpsa_RC_MAXERR           (-100)

struct dpi_reg_packet {
    unsigned short timeout;
    long int priority;
    char *group_p;
    struct dpi_reg_packet *next_p;
};

struct dpi_ureg_packet {
    char reason_code;
    char *group_p;
    struct dpi_ureg_packet *next_p;
};

struct dpi_get_packet {
    char *object_p;
    char *group_p;
    char *instance_p;
    struct dpi_get_packet *next_p;
};

struct dpi_next_packet {
    char *object_p;
    char *group_p;
    char *instance_p;
    struct dpi_next_packet *next_p;
};

struct snmp_dpi_u64 {
    unsigned long high;
    unsigned long low;
};
typedef struct snmp_dpi_u64 snmp_dpi_u64;

struct dpi_set_packet {
    char *object_p;
    char *group_p;
    char *instance_p;
    unsigned char value_type;
    unsigned short value_len;
    char *value_p;
    struct dpi_set_packet *next_p;
};

struct dpi_resp_packet {
    char error_code;
    unsigned long int error_index;
#define resp_priority error_index
    struct dpi_set_packet *varBind_p;
};

struct dpi_trap_packet {
    long int generic;
    long int specific;
    struct dpi_set_packet *varBind_p;
    char *enterprise_p;
};

struct dpi_open_packet {
    char *oid_p;
    char *description_p;
    unsigned short timeout;
    unsigned short max_varBinds;
    char character_set;
    unsigned short password_len;
    unsigned char *password_p;
};

struct dpi_close_packet {
    char reason_code;
};

typedef struct snmp_dpi_hdr             snmp_dpi_hdr;
typedef struct dpi_open_packet          snmp_dpi_open_packet;
typedef struct dpi_close_packet         snmp_dpi_close_packet;
typedef struct dpi_reg_packet           snmp_dpi_reg_packet;
typedef struct dpi_ureg_packet          snmp_dpi_ureg_packet;
typedef struct dpi_get_packet           snmp_dpi_get_packet;
typedef struct dpi_next_packet          snmp_dpi_next_packet;
typedef struct dpi_set_packet           snmp_dpi_set_packet;
typedef struct dpi_resp_packet          snmp_dpi_resp_packet;
typedef struct dpi_trap_packet          snmp_dpi_trap_packet;

#define snmp_dpi_hdr_NULL_p             ((snmp_dpi_hdr *)0)
#define snmp_dpi_open_packet_NULL_p     ((snmp_dpi_open_packet *)0)
#define snmp_dpi_close_packet_NULL_p    ((snmp_dpi_close_packet *)0)
#define snmp_dpi_get_packet_NULL_p      ((snmp_dpi_get_packet *)0)
#define snmp_dpi_next_packet_NULL_p     ((snmp_dpi_next_packet *)0)
#define snmp_dpi_set_packet_NULL_p      ((snmp_dpi_set_packet *)0)
#define snmp_dpi_resp_packet_NULL_p     ((snmp_dpi_resp_packet *)0)
#define snmp_dpi_trap_packet_NULL_p     ((snmp_dpi_trap_packet *)0)
#define snmp_dpi_reg_packet_NULL_p      ((snmp_dpi_reg_packet *)0)
#define snmp_dpi_ureg_packet_NULL_p     ((snmp_dpi_ureg_packet *)0)

struct snmp_dpi_hdr {
    unsigned char proto_major;
    unsigned char proto_version;
#define proto_minor proto_version
    unsigned char proto_release;
    unsigned short packet_id;
    unsigned char packet_type;
    union {
        snmp_dpi_reg_packet   *reg_p;
        snmp_dpi_ureg_packet  *ureg_p;
        snmp_dpi_get_packet   *get_p;
        snmp_dpi_next_packet  *next_p;
        snmp_dpi_set_packet   *set_p;
        snmp_dpi_resp_packet  *resp_p;
        snmp_dpi_trap_packet  *trap_p;
        snmp_dpi_open_packet  *open_p;
        snmp_dpi_close_packet *close_p;
        unsigned char         *any_p;
    } data_u;
};

/* A message on the subagent's data queue. */
typedef struct {
    char msgid[10];
    char fun_code[2];
    char msgdata[68];
} sa_dataq_msg;

#ifndef __ILEC400__
extern "C" {
#endif

void debugDPI(int level);
snmp_dpi_hdr *pDPIpacket(unsigned char *packet_p);
void fDPIparse(snmp_dpi_hdr *hdr_p);
void fDPIset(snmp_dpi_set_packet *packet_p);
#define DPI_NATIVE_CSET  0
#define DPI_ASCII_CSET   1
unsigned char *mkDPIopen(char *oid_p, char *description_p,
    unsigned long timeout, unsigned long max_varBinds, char character_set,
    unsigned long password_len, unsigned char *password_p);
unsigned char *mkDPIclose(char reason_code);
#define DPI_BULK_NO   0
#define DPI_BULK_YES  1
unsigned char *mkDPIregister(unsigned short timeout, long int priority,
    char *group_p, char bulk_select);
unsigned char *mkDPIunregister(char reason_code, char *group_p);
#define mkDPIAreYouThere mkDPIayt
unsigned char *mkDPIayt(void);
unsigned char *mkDPIresponse(snmp_dpi_hdr *hdr_p, long int ret_code,
    long int ret_index, snmp_dpi_set_packet *packet_p);
unsigned char *mkDPItrap(long int generic, long int specific,
    snmp_dpi_set_packet *packet_p, char *enterprise_p);
snmp_dpi_set_packet *mkDPIset(snmp_dpi_set_packet *packet_p,
    char *group_p, char *instance_p, int value_type, int value_len,
    void *value_p);
int connectSNMP(char *queue, char *library, long int timeout);
int disconnectSNMP(char *queue, char *library, long int timeout);
int receiveDPIpacket(sa_dataq_msg *msg_p, void *packet_p,
    unsigned long int *length_p);
int sendDPIpacket(void *packet_p, int length);
int waitDPIpacket(long int timeout, void *packet_p,
    unsigned long int *length_p);

#ifndef __ILEC400__
}
#endif

/* A packet's length: its first two bytes, plus two. */
#define DPI_PACKET_LEN(packet) (((packet) == (void *)0) ? 0 : \
    (*((unsigned char *)(packet)) * 256 + \
    *(((unsigned char *)(packet)) + 1)) + 2)

#pragma datamodel(pop)
#endif

#endif
