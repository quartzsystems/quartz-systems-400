/* Copyright (C), 2026 Quartz Systems. Some rights reserved. This work */
/* is licensed under the terms of the MIT license which can be found in */
/* the root directory of this project.                                  */
/*                                                                      */
/* QTOMEAPI: QS/400's SNMP manager interface (service program QTOMEAPI). */
/* Written for QS/400 from runtime/snmpmgr; see docs/SNMP.md section 14. */
/* Structures use 16-byte pointers (datamodel P128).                    */

#ifndef QS400_QTOMEAPI_H
#define QS400_QTOMEAPI_H

#if (__OS400_TGTVRM__ >= 510)
#pragma datamodel(P128)
#endif

/* Error status an agent answers, in snmppdu.error_status. */
#define API_SNMP_ERROR_noError             0
#define API_SNMP_ERROR_tooBig              1
#define API_SNMP_ERROR_noSuchName          2
#define API_SNMP_ERROR_badValue            3
#define API_SNMP_ERROR_genErr              5
#define API_SNMP_ERROR_wrongValue          10
#define API_SNMP_ERROR_notWriteable        17

/* What every function returns. */
#define API_RC_OK                               0
#define API_RC_ERROR                           (-1)
#define API_RC_OUT_OF_MEMORY                   (-4)
#define API_RC_OUT_OF_BUFFER                   (-5)
#define API_RC_OUT_OF_VARBINDS                 (-6)
#define API_RC_SNMP_OUT_OF_VARBINDS            (-7)
#define API_RC_SNMP_INVALID_OID                (-9)
#define API_RC_INVALID_VALUE                   (-10)
#define API_RC_INVALID_VALUE_REP               (-11)
#define API_RC_DECODE_ERROR                    (-12)
#define API_RC_ENCODE_ERROR                    (-13)
#define API_RC_TIMEOUT                         (-18)
#define API_RC_INVALID_PDU_TYPE                (-21)
#define API_RC_USM_UNSUPPORTED_SECLEVEL        (-64)
#define API_RC_INVALID_IP_ADDRESS              (-103)
#define API_RC_INVALID_COMMUNITY_NAME_LENGTH   (-104)
#define API_RC_INVALID_TIMEOUT_PARM            (-108)
#define API_RC_UNKNOWN_HOST                    (-110)
#define API_RC_INVALID_OID                     (-112)
#define API_RC_INVALID_PDU_POINTER             (-113)
#define API_RC_INVALID_HOST_POINTER            (-114)
#define API_RC_INVALID_COMMUNITY_POINTER       (-115)
#define API_RC_INVALID_USM_USER_POINTER        (-116)
#define API_RC_UNKNOWN_USM_USER                (-117)
#define API_RC_INVALID_AUTH_CB_POINTER         (-118)
#define API_RC_INVALID_AUTH_CB                 (-119)
#define API_RC_LOCALIZED_USM_USER              (-120)
#define API_RC_SNMPV3_NOT_ALLOWED              (-121)
#define API_RC_INVALID_RESPONSE_PDU_PTR        (-122)
#define API_RC_INVALID_GETBULK_REQUEST         (-123)
#define API_RC_SNMPV1_NOT_ALLOWED              (-124)
#define API_RC_UNKNOWN_CONTEXT                 (-125)
#define API_RC_INVALID_CONTEXT_POINTER         (-126)
#define API_RC_INVALID_CONTEXT                 (-127)
#define API_RC_SOCKET_ERROR                    (-201)
#define API_RC_NOT_OK                          (-202)
#define API_RC_DOMAIN_ERROR                     241
#define API_RC_INVALID_POINTER                  242
#define API_RC_INVALID_PTR_TYPE                 243

/* A warning: a value was longer than its varbind's val_len. */
#define API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN        1

/* A varbind's asn_type. */
#define API_ASN_UNKNOWN             0x00
#define API_ASN_INTEGER             0x02
#define API_ASN_OCTET_STRING        0x04
#define API_ASN_NULL                0x05
#define API_ASN_OBJECT_IDENTIFIER   0x06
#define API_ASN_IpAddress           0x40
#define API_ASN_Counter             0x41
#define API_ASN_Gauge               0x42
#define API_ASN_TimeTicks           0x43
#define API_ASN_Opaque              0x44
#define API_ASN_NsapAddress         0x45
#define API_ASN_Counter64           0x46
#define API_ASN_UInteger32          0x47
/* QS/400: the exceptions a version 3 answer may hold (val_len 0). */
#define API_ASN_noSuchObject        0x80
#define API_ASN_noSuchInstance      0x81
#define API_ASN_endOfMibView        0x82

/* snmppdu.pdu_type. */
#define GET_PDU_TYPE           0xa0
#define GETNEXT_PDU_TYPE       0xa1
#define RESPONSE_PDU_TYPE      0xa2
#define SET_PDU_TYPE           0xa3
#define GETBULK_PDU_TYPE       0xa5

/* A trap as the trap manager passes it on (exit point ZCAT0100). */
typedef struct Qzca_Ext_Header {
    char Trap_Hdr[10];
    char Trap_Hdr_Type[2];
} Qzca_Ext_header;

typedef struct Qzca_Ext_Varbind {
    int Name_Len;
    int Name_Displacement;
    int Value_Length;
    int Value_Displacement;
    int Value_Type;
} Qzca_Ext_Varbind;

typedef struct Qzca_Ext_TrapData {
    int Vers;
    int Community_Length;
    int Community_Displacement;
    int Enterprise_Length;
    int Enterprise_Displacement;
    int Agent_Length;
    int Agent_Displacement;
    int Trap_Type;
    int Specific_Trap;
    int Timestamp;
    int Varbind_Num;
    int Varbind_Displacement;
    /* then Varbind_Num Qzca_Ext_Varbind entries */
} Qzca_Ext_TrapData;

/* The longest OID text and value. */
#define API_MAX_OID_SIZE        1500
#define API_MAX_VALUE_SIZE      32767

/* One variable binding (64 bytes): next at 0, oid at 16, asn_type at  */
/* 32, val_len at 36, val at 48. oid is dotted text ending in a NUL.   */
/* On a get, val points to val_len bytes the caller owns; on return    */
/* val_len is the value's length.                                      */
typedef struct _varBind {
    struct _varBind *next;
    char *oid;
    unsigned char asn_type;
    int val_len;
    union {
        int *int_val;
        char *str_val;
    } val;
} varBind;

/* A request (32 bytes): pdu_type at 0, error_status at 4, error_index */
/* at 8, the bindings at 16.                                           */
typedef struct {
    unsigned char pdu_type;
    int error_status;
    int error_index;
    varBind *varbind;
} snmppdu;

/* A GetBulk request, laid out as snmppdu. */
typedef struct {
    unsigned char pdu_type;
    int non_repeaters;
    int maximum_repetitions;
    varBind *varbind;
} snmppdu_bulk;

/* An agent discovered by snmpDiscover_v3; its contents are the system's. */
typedef void *snmp_auth_cb;

#ifndef __ILEC400__
extern "C" {
#endif

int snmpGet(snmppdu *pdu, char *host, unsigned long time_out,
    char *community, unsigned long community_len);
int snmpGetnext(snmppdu *pdu, char *host, unsigned long time_out,
    char *community, unsigned long community_len);
int snmpSet(snmppdu *pdu, char *host, unsigned long time_out,
    char *community, unsigned long community_len);
int snmpDiscover_v3(char *host, unsigned long time_out,
    snmp_auth_cb *auth_cb);
int snmpFreeAuthCB_v3(snmp_auth_cb *auth_cb);
int snmpGet_v3(snmppdu *pdu, char *host, unsigned long time_out,
    char *user, snmp_auth_cb *auth_cb);
int snmpGetbulk_v3(snmppdu_bulk *pdu, char *host, unsigned long time_out,
    char *user, snmp_auth_cb *auth_cb, snmppdu *response);
int snmpGetnext_v3(snmppdu *pdu, char *host, unsigned long time_out,
    char *user, snmp_auth_cb *auth_cb);
int snmpSet_v3(snmppdu *pdu, char *host, unsigned long time_out,
    char *user, snmp_auth_cb *auth_cb);
int snmpSetContext_v3(char *context, snmp_auth_cb *auth_cb);

#ifndef __ILEC400__
}
#endif

#if (__OS400_TGTVRM__ >= 510)
#pragma datamodel(pop)
#endif

#endif
