use core::ffi::c_void;
use core::ptr::{null, null_mut};
use core::time::Duration;
use dx_os_sys::job_object::{JobObject, Limit};
use dx_os_sys::{nt, win32};
use std::os::windows::io::{
    AsHandle as _, AsRawHandle as _, BorrowedHandle, FromRawHandle as _, OwnedHandle,
};
use std::time::Instant;

use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA,
    ERROR_NOT_ALL_ASSIGNED, GetLastError, HANDLE, LUID,
};
use windows_sys::Win32::NetworkManagement::NetManagement::{
    LOCALGROUP_INFO_0, LOCALGROUP_MEMBERS_INFO_3, MAX_PREFERRED_LENGTH, NetApiBufferFree,
    NetLocalGroupAdd, NetLocalGroupAddMembers, NetLocalGroupDel, NetLocalGroupEnum, NetUserAdd,
    NetUserDel, UF_DONT_EXPIRE_PASSWD, UF_PASSWD_CANT_CHANGE, UF_SCRIPT, USER_INFO_1,
    USER_PRIV_USER,
};
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FWP_ACTION_BLOCK, FWP_ACTION_PERMIT, FWP_BYTE_BLOB, FWP_CONDITION_FLAG_IS_LOOPBACK,
    FWP_CONDITION_VALUE0, FWP_CONDITION_VALUE0_0, FWP_MATCH_EQUAL, FWP_MATCH_FLAGS_ALL_SET,
    FWP_SECURITY_DESCRIPTOR_TYPE, FWP_UINT8, FWP_UINT16, FWP_UINT32, FWP_VALUE0, FWP_VALUE0_0,
    FWPM_CONDITION_ALE_USER_ID, FWPM_CONDITION_FLAGS, FWPM_CONDITION_IP_REMOTE_PORT,
    FWPM_FILTER_CONDITION0, FWPM_FILTER0, FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6, FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6, FWPM_SESSION_FLAG_DYNAMIC, FWPM_SESSION0, FwpmEngineClose0,
    FwpmEngineOpen0, FwpmFilterAdd0,
};
use windows_sys::Win32::Security::Authentication::Identity::RtlGenRandom;
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetNamedSecurityInfoW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SE_KERNEL_OBJECT,
    SetEntriesInAclW, SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, AdjustTokenPrivileges, DACL_SECURITY_INFORMATION, DeleteAce, EqualSid,
    GetAce, GetSecurityDescriptorLength, INHERITED_ACE, LUID_AND_ATTRIBUTES, LookupAccountNameW,
    LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessWithLogonW, GetCurrentProcess, LOGON_WITH_PROFILE, PROCESS_INFORMATION,
    STARTUPINFOW,
};
use windows_sys::Win32::UI::Shell::DeleteProfileW;
use windows_sys::core::GUID;

use crate::args::{
    Config, HOST_GROUP, Mode, acl_waves, environment, logon_command_line, password, path_key,
    stale_groups,
};
use crate::sys::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, DENY_ACCESS, GRANT_ACCESS, LocalMem, NamedLock,
    REVOKE_ACCESS, STARTF_USESTDHANDLES, check, path_lock_name, process_token, set_access,
    start_in_job, std_handles, trustee_entry, user_defaults, wait_exit, wide, wide_text,
    with_acl_lock, write_acl, write_acl_here,
};

const RPC_C_AUTHN_DEFAULT: u32 = 0xFFFF_FFFF;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_MEMBER_IN_ALIAS: u32 = 1378;
const ERROR_ALIAS_EXISTS: u32 = 1379;
const BLOCK_WEIGHT: u8 = 1;
const PERMIT_WEIGHT: u8 = 10;
const DNS_BLOCK_WEIGHT: u8 = 15;
const DNS_PORT: u16 = 53;
const PORT_ALL_ACCESS: u32 = 0x001F_0001;
const SC_MANAGER_CONNECT: u32 = 1;
const SERVICE_QUERY_STATUS: u32 = 4;
const SC_STATUS_PROCESS_INFO: i32 = 0;
const DNS_PORT_LOCK: &str = "Global\\dx_hermetic_dnsresolver_acl";
const HOST_DENIES_LOCK: &str = "Global\\dx-hermetic-host-denies";
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;

#[link(name = "advapi32", kind = "raw-dylib")]
// SAFETY: the declarations match the advapi32 signatures of these functions.
unsafe extern "system" {
    fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> HANDLE;
    fn OpenServiceW(manager: HANDLE, name: *const u16, access: u32) -> HANDLE;
    fn QueryServiceStatusEx(
        service: HANDLE,
        level: i32,
        buffer: *mut u8,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn CloseServiceHandle(handle: HANDLE) -> i32;
}

struct ServiceHandle(HANDLE);

impl ServiceHandle {
    fn new(raw: HANDLE, what: &str) -> Result<Self, String> {
        if raw.is_null() {
            return Err(format!(
                "cannot open {what}: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self(raw))
    }
}

impl Drop for ServiceHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and closed only here.
        let _unused = unsafe { CloseServiceHandle(self.0) };
    }
}

struct Engine(HANDLE);

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: the engine handle is open and closed only here.
        let _unused = unsafe { FwpmEngineClose0(self.0) };
    }
}

struct NetBuffer(*mut u8);

impl Drop for NetBuffer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the buffer came from a NetApi call and is freed only here.
            let _unused = unsafe { NetApiBufferFree(self.0 as *const c_void) };
        }
    }
}

struct Session {
    acl_paths: Vec<String>,
    created: bool,
    dns_pid: u32,
    dns_port: Option<OwnedHandle>,
    engine: Option<Engine>,
    job: Option<JobObject>,
    sid: Vec<u8>,
    sid_text: String,
    user: Vec<u16>,
}

impl Session {
    fn sid(&mut self) -> *mut c_void {
        self.sid.as_mut_ptr().cast()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let sid = self.sid();
        if let Some(job) = self.job.take() {
            end_job(&job);
        }
        for path in &self.acl_paths {
            drop(remove_access(path, sid));
        }
        if let Some(port) = self.dns_port.take()
            && let Err(err) = set_port_access(port.as_handle(), sid, REVOKE_ACCESS)
        {
            eprintln!("appcontainer_run: {err}");
        }
        if self.created {
            if !self.sid_text.is_empty() {
                delete_profile(&self.sid_text);
            }
            // SAFETY: user is a NUL-terminated wide name and null selects the local server.
            let _unused = unsafe { NetUserDel(null(), self.user.as_ptr()) };
        }
        self.engine = None;
    }
}

fn end_job(job: &JobObject) {
    drop(job.terminate(1));
    for _ in 0..100_u32 {
        if job.active_processes().is_ok_and(|active| active > 0) {
            std::thread::sleep(Duration::from_millis(100));
        } else {
            break;
        }
    }
}

fn delete_profile(sid: &str) {
    let sid_wide = wide(sid);
    let mut err = None;
    for _ in 0..60_u32 {
        // SAFETY: sid is a NUL-terminated wide string and null selects the local machine.
        if unsafe { DeleteProfileW(sid_wide.as_ptr(), null(), null()) } != 0 {
            return;
        }
        let last = std::io::Error::last_os_error();
        if last.raw_os_error() == Some(ERROR_FILE_NOT_FOUND.cast_signed()) {
            return;
        }
        err = Some(last);
        std::thread::sleep(Duration::from_millis(250));
    }
    if let Some(err) = err {
        eprintln!("appcontainer_run: cannot delete the run account's profile: {err}");
    }
}

fn random_password() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    let len = u32::try_from(bytes.len())
        .map_err(|err| format!("cannot size the random bytes: {err}"))?;
    // SAFETY: bytes is a valid buffer of the length passed.
    if !unsafe { RtlGenRandom(bytes.as_mut_ptr().cast(), len) } {
        return Err("cannot get random bytes for the account password".to_owned());
    }
    Ok(password(&bytes))
}

fn create_user(session: &mut Session, password: &str) -> Result<(), String> {
    let mut password_wide = wide(password);
    let mut comment = wide("dx hermetic run");
    let info = USER_INFO_1 {
        usri1_name: session.user.as_mut_ptr(),
        usri1_password: password_wide.as_mut_ptr(),
        usri1_password_age: 0,
        usri1_priv: USER_PRIV_USER,
        usri1_home_dir: null_mut(),
        usri1_comment: comment.as_mut_ptr(),
        usri1_flags: UF_SCRIPT | UF_DONT_EXPIRE_PASSWD | UF_PASSWD_CANT_CHANGE,
        usri1_script_path: null_mut(),
    };
    let mut bad = 0u32;
    // SAFETY: info is a valid USER_INFO_1 whose strings outlive the call; bad is an out-pointer.
    let code = unsafe { NetUserAdd(null(), 1, core::ptr::from_ref(&info).cast(), &raw mut bad) };
    if code == ERROR_ACCESS_DENIED {
        return Err(
            "NetUserAdd failed with error 5: the user backend must run elevated (as administrator)"
                .to_owned(),
        );
    }
    check(code, "creating the local account")?;
    session.created = true;
    add_member(
        &session.user,
        "Users",
        "adding the account to the Users group (it needs the local logon right)",
    )
}

fn add_member(user: &[u16], group: &str, what: &str) -> Result<(), String> {
    let mut member = user.to_vec();
    let info = LOCALGROUP_MEMBERS_INFO_3 {
        lgrmi3_domainandname: member.as_mut_ptr(),
    };
    // SAFETY: info outlives the call and holds a member name, as level 3 requires.
    let code = unsafe {
        NetLocalGroupAddMembers(
            null(),
            wide(group).as_ptr(),
            3,
            core::ptr::from_ref(&info).cast(),
            1,
        )
    };
    if code == ERROR_MEMBER_IN_ALIAS {
        return Ok(());
    }
    check(code, what)
}

fn account_sid(name: &[u16]) -> Result<Vec<u8>, String> {
    let (mut sid_len, mut domain_len, mut kind) = (0u32, 0u32, 0i32);
    // SAFETY: name is NUL-terminated and the null buffers only request the required sizes.
    let _unused = unsafe {
        LookupAccountNameW(
            null(),
            name.as_ptr(),
            null_mut(),
            &raw mut sid_len,
            null_mut(),
            &raw mut domain_len,
            &raw mut kind,
        )
    };
    let mut sid = vec![0u8; sid_len as usize];
    let mut domain = vec![0u16; domain_len as usize];
    // SAFETY: sid and domain are buffers of the lengths passed and name is NUL-terminated.
    let found = unsafe {
        LookupAccountNameW(
            null(),
            name.as_ptr(),
            sid.as_mut_ptr().cast(),
            &raw mut sid_len,
            domain.as_mut_ptr(),
            &raw mut domain_len,
            &raw mut kind,
        )
    };
    if found == 0 {
        return Err(format!(
            "cannot look up the SID of {}: {}",
            String::from_utf16_lossy(name.strip_suffix(&[0]).unwrap_or(name)),
            std::io::Error::last_os_error()
        ));
    }
    Ok(sid)
}

fn look_up_sid(session: &mut Session) -> Result<(), String> {
    session.sid = account_sid(&session.user)?;
    let mut text = LocalMem::<u16>::null();
    // SAFETY: session.sid() is a valid SID and text.out() is a valid out-pointer.
    if unsafe { ConvertSidToStringSidW(session.sid(), text.out()) } == 0 {
        return Err(format!(
            "cannot print the account SID: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: text is the NUL-terminated string ConvertSidToStringSidW returned.
    session.sid_text = unsafe { wide_text(text.get()) };
    Ok(())
}

fn add_filter(
    engine: &Engine,
    layer: GUID,
    action: u32,
    weight: u8,
    conditions: &mut [FWPM_FILTER_CONDITION0],
) -> Result<(), String> {
    let mut name = wide("dx hermetic");
    // SAFETY: FWPM_FILTER0 is plain C data for which all-zero is valid.
    let mut filter: FWPM_FILTER0 = unsafe { core::mem::zeroed() };
    filter.displayData.name = name.as_mut_ptr();
    filter.layerKey = layer;
    filter.weight = FWP_VALUE0 {
        r#type: FWP_UINT8,
        Anonymous: FWP_VALUE0_0 { uint8: weight },
    };
    filter.numFilterConditions = u32::try_from(conditions.len())
        .map_err(|err| format!("too many filter conditions: {err}"))?;
    filter.filterCondition = conditions.as_mut_ptr();
    filter.action.r#type = action;
    let mut id = 0u64;
    check(
        // SAFETY: engine is open and filter, whose pointers outlive the call, is initialised.
        unsafe { FwpmFilterAdd0(engine.0, &raw const filter, null_mut(), &raw mut id) },
        "adding a network filter",
    )
}

fn block_network(session: &mut Session) -> Result<(), String> {
    // SAFETY: FWPM_SESSION0 is plain C data for which all-zero is valid.
    let mut wfp: FWPM_SESSION0 = unsafe { core::mem::zeroed() };
    let mut label = wide("dx hermetic");
    wfp.displayData.name = label.as_mut_ptr();
    wfp.flags = FWPM_SESSION_FLAG_DYNAMIC;
    let mut raw: HANDLE = null_mut();
    check(
        // SAFETY: wfp is valid, label outlives the call and raw is a valid out-pointer.
        unsafe {
            FwpmEngineOpen0(null(), RPC_C_AUTHN_DEFAULT, null(), &raw const wfp, &raw mut raw)
        },
        "opening the filtering engine",
    )?;
    let engine = session.engine.insert(Engine(raw));

    let sddl = wide(&format!("O:LSD:(A;;CC;;;{})", session.sid_text));
    let mut descriptor = LocalMem::<c_void>::null();
    // SAFETY: sddl is NUL-terminated and descriptor.out() is a valid out-pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            descriptor.out(),
            null_mut(),
        )
    } == 0
    {
        return Err("cannot build the account match for the network filters".to_owned());
    }
    let mut blob = FWP_BYTE_BLOB {
        // SAFETY: descriptor was just returned by the conversion above.
        size: unsafe { GetSecurityDescriptorLength(descriptor.get()) },
        data: descriptor.get().cast(),
    };
    let blob_ptr: *mut FWP_BYTE_BLOB = &raw mut blob;
    add_account_filters(engine, blob_ptr)
}

fn add_account_filters(engine: &Engine, blob: *mut FWP_BYTE_BLOB) -> Result<(), String> {
    let mut result = Ok(());
    for layer in [
        FWPM_LAYER_ALE_AUTH_CONNECT_V4,
        FWPM_LAYER_ALE_AUTH_CONNECT_V6,
    ] {
        result = result.and_then(|()| {
            add_filter(
                engine,
                layer,
                FWP_ACTION_BLOCK,
                DNS_BLOCK_WEIGHT,
                &mut [account_condition(blob), dns_condition()],
            )
        });
    }
    for layer in [
        FWPM_LAYER_ALE_AUTH_CONNECT_V4,
        FWPM_LAYER_ALE_AUTH_CONNECT_V6,
        FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
        FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6,
    ] {
        result = result
            .and_then(|()| {
                add_filter(
                    engine,
                    layer,
                    FWP_ACTION_BLOCK,
                    BLOCK_WEIGHT,
                    &mut [account_condition(blob)],
                )
            })
            .and_then(|()| {
                add_filter(
                    engine,
                    layer,
                    FWP_ACTION_PERMIT,
                    PERMIT_WEIGHT,
                    &mut [account_condition(blob), loopback_condition()],
                )
            });
    }
    result
}

fn account_condition(blob: *mut FWP_BYTE_BLOB) -> FWPM_FILTER_CONDITION0 {
    // SAFETY: FWPM_FILTER_CONDITION0 is plain C data for which all-zero is valid.
    let mut condition: FWPM_FILTER_CONDITION0 = unsafe { core::mem::zeroed() };
    condition.fieldKey = FWPM_CONDITION_ALE_USER_ID;
    condition.matchType = FWP_MATCH_EQUAL;
    condition.conditionValue = FWP_CONDITION_VALUE0 {
        r#type: FWP_SECURITY_DESCRIPTOR_TYPE,
        Anonymous: FWP_CONDITION_VALUE0_0 { sd: blob },
    };
    condition
}

fn loopback_condition() -> FWPM_FILTER_CONDITION0 {
    // SAFETY: FWPM_FILTER_CONDITION0 is plain C data for which all-zero is valid.
    let mut condition: FWPM_FILTER_CONDITION0 = unsafe { core::mem::zeroed() };
    condition.fieldKey = FWPM_CONDITION_FLAGS;
    condition.matchType = FWP_MATCH_FLAGS_ALL_SET;
    condition.conditionValue = FWP_CONDITION_VALUE0 {
        r#type: FWP_UINT32,
        Anonymous: FWP_CONDITION_VALUE0_0 {
            uint32: FWP_CONDITION_FLAG_IS_LOOPBACK,
        },
    };
    condition
}

fn dns_condition() -> FWPM_FILTER_CONDITION0 {
    // SAFETY: FWPM_FILTER_CONDITION0 is plain C data for which all-zero is valid.
    let mut condition: FWPM_FILTER_CONDITION0 = unsafe { core::mem::zeroed() };
    condition.fieldKey = FWPM_CONDITION_IP_REMOTE_PORT;
    condition.matchType = FWP_MATCH_EQUAL;
    condition.conditionValue = FWP_CONDITION_VALUE0 {
        r#type: FWP_UINT16,
        Anonymous: FWP_CONDITION_VALUE0_0 { uint16: DNS_PORT },
    };
    condition
}

fn enable_debug_privilege() -> Result<(), String> {
    let mut luid = LUID {
        LowPart: 0,
        HighPart: 0,
    };
    // SAFETY: the wide name outlives the call and luid is a valid out-pointer.
    if unsafe { LookupPrivilegeValueW(null(), wide("SeDebugPrivilege").as_ptr(), &raw mut luid) }
        == 0
    {
        return Err("cannot look up SeDebugPrivilege".to_owned());
    }
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    let token = process_token(TOKEN_ADJUST_PRIVILEGES)?;
    // SAFETY: token is open and privileges outlives the call; the previous-state pointers are null.
    let adjusted = unsafe {
        AdjustTokenPrivileges(
            token.as_raw_handle(),
            0,
            &raw const privileges,
            0,
            null_mut(),
            null_mut(),
        )
    };
    // SAFETY: GetLastError has no preconditions.
    let enabled = adjusted != 0 && unsafe { GetLastError() } != ERROR_NOT_ALL_ASSIGNED;
    if enabled {
        Ok(())
    } else {
        Err("cannot enable SeDebugPrivilege to reach the DNS Client service".to_owned())
    }
}

fn dns_client_pid() -> Result<u32, String> {
    // SAFETY: null machine and database name are allowed; a null result is checked.
    let raw = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    let manager = ServiceHandle::new(raw, "the service manager")?;
    let name = wide("Dnscache");
    // SAFETY: manager is open and name outlives the call; a null result is checked.
    let service_raw = unsafe { OpenServiceW(manager.0, name.as_ptr(), SERVICE_QUERY_STATUS) };
    let service = ServiceHandle::new(service_raw, "the Dnscache service")?;
    let mut status = [0u32; 9];
    let mut needed = 0u32;
    let status_size = u32::try_from(size_of_val(&status))
        .map_err(|err| format!("cannot size the service status: {err}"))?;
    // SAFETY: service is open and status is a buffer of the size passed.
    let ok = unsafe {
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            status.as_mut_ptr().cast(),
            status_size,
            &raw mut needed,
        )
    } != 0;
    match status.get(7) {
        Some(&pid) if ok && pid != 0 => Ok(pid),
        _ => Err("cannot find the process of the Dnscache service".to_owned()),
    }
}

fn find_dns_port() -> Result<OwnedHandle, String> {
    let pid = dns_client_pid()?;
    let entries =
        nt::system_handles().map_err(|err| format!("cannot list the system handles: {err}"))?;
    let process = win32::open(pid, win32::Access::Duplicate)
        .map_err(|err| format!("cannot open the Dnscache process {pid}: {err}"))?;
    // SAFETY: GetCurrentProcess takes no arguments and returns a pseudo handle.
    let current = unsafe { GetCurrentProcess() };
    let mut seen = Vec::new();
    for entry in entries.iter().filter(|entry| entry.pid == pid as usize) {
        let mut raw: HANDLE = null_mut();
        // SAFETY: process has PROCESS_DUP_HANDLE access, the source handle is a value in it
        // and raw is a valid out-pointer.
        let duplicated = unsafe {
            DuplicateHandle(
                process.as_raw_handle(),
                entry.handle as HANDLE,
                current,
                &raw mut raw,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if duplicated == 0 {
            continue;
        }
        // SAFETY: DuplicateHandle succeeded, so raw is a new handle owned by the caller.
        let copy = unsafe { OwnedHandle::from_raw_handle(raw) };
        // Only ALPC ports are named here: a name query on some pipes never returns.
        if nt::object_type_name(copy.as_handle()).ok().as_deref() == Some("ALPC Port") {
            let name = nt::object_name(copy.as_handle()).unwrap_or_default();
            if name.to_ascii_lowercase().ends_with("\\dnsresolver") {
                return Ok(copy);
            }
            seen.push(name);
        }
    }
    Err(format!(
        "no DNSResolver ALPC port in the Dnscache process {pid}; its ports: {seen:?}"
    ))
}

fn set_port_access(port: BorrowedHandle<'_>, sid: *mut c_void, mode: i32) -> Result<(), String> {
    let _lock = NamedLock::acquire(DNS_PORT_LOCK)?;
    let raw_port = port.as_raw_handle();
    let mut old: *mut ACL = null_mut();
    let mut descriptor = LocalMem::<c_void>::null();
    let mut merged = LocalMem::<ACL>::null();
    let entry = trustee_entry(sid, PORT_ALL_ACCESS, mode);

    check(
        // SAFETY: port is an open handle; old and descriptor are valid out-pointers.
        unsafe {
            GetSecurityInfo(
                raw_port,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &raw mut old,
                null_mut(),
                descriptor.out(),
            )
        },
        "reading the ACL of the DNSResolver port",
    )?;
    if old.is_null() {
        return Err("the DNSResolver port has no ACL to add the account's deny entry to".to_owned());
    }
    check(
        // SAFETY: entry is valid, old is non-null and merged is a valid out-pointer.
        unsafe { SetEntriesInAclW(1, &raw const entry, old, merged.out()) },
        "building the ACL of the DNSResolver port",
    )?;
    check(
        // SAFETY: port is an open handle and merged is the ACL built above.
        unsafe {
            SetSecurityInfo(
                raw_port,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                merged.get(),
                null(),
            )
        },
        "setting the ACL of the DNSResolver port (the duplicated handle needs WRITE_DAC)",
    )
}

fn deny_dns_client(session: &mut Session) -> Result<(), String> {
    enable_debug_privilege()?;
    let pid = dns_client_pid()?;
    let port = find_dns_port()?;
    set_port_access(port.as_handle(), session.sid(), DENY_ACCESS)?;
    session.dns_port = Some(port);
    session.dns_pid = pid;
    Ok(())
}

fn check_dns_client(session: &Session) -> Result<(), String> {
    if session.dns_pid != 0 && dns_client_pid()? != session.dns_pid {
        return Err(
            "the Dnscache service restarted, so the run account's DNS deny is gone".to_owned(),
        );
    }
    Ok(())
}

fn spawn(config: &Config, session: &Session, password: &str) -> Result<i32, String> {
    // SAFETY: STARTUPINFOW is plain C data for which all-zero is valid.
    let mut startup: STARTUPINFOW = unsafe { core::mem::zeroed() };
    startup.cb = u32::try_from(size_of::<STARTUPINFOW>())
        .map_err(|err| format!("cannot size the startup info: {err}"))?;
    startup.dwFlags = STARTF_USESTDHANDLES;
    [startup.hStdInput, startup.hStdOutput, startup.hStdError] = std_handles();
    let parent: Vec<(String, String)> = std::env::vars_os()
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        })
        .collect();
    let (environment, _) = environment(&parent, &user_defaults()?);
    let dir = std::env::current_dir().map_err(|err| format!("cannot read the directory: {err}"))?;
    let cwd = wide(&dir.to_string_lossy());
    check_dns_client(session)?;
    let mut line = wide(&logon_command_line(&config.command)?);
    let domain = wide(".");
    let password_wide = wide(password);
    // SAFETY: PROCESS_INFORMATION is plain C data for which all-zero is valid.
    let mut info: PROCESS_INFORMATION = unsafe { core::mem::zeroed() };
    let mut attempts = 0_u32;
    let created = loop {
        // SAFETY: the strings are NUL-terminated and outlive the call; line is writable.
        let created = unsafe {
            CreateProcessWithLogonW(
                session.user.as_ptr(),
                domain.as_ptr(),
                password_wide.as_ptr(),
                LOGON_WITH_PROFILE,
                null(),
                line.as_mut_ptr(),
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                cwd.as_ptr(),
                &raw const startup,
                &raw mut info,
            )
        };
        // SAFETY: GetLastError has no preconditions.
        let busy = unsafe { GetLastError() } == 1056;
        attempts += 1;
        if created != 0 || !busy || attempts >= 20 {
            break created;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    if created == 0 {
        return Err(format!(
            "cannot start {} as the run account: {}",
            config.command.first().map_or("", String::as_str),
            std::io::Error::last_os_error()
        ));
    }
    let job = session
        .job
        .as_ref()
        .ok_or_else(|| "the run has no job object".to_owned())?;
    let process = start_in_job(&info, job)?;
    loop {
        let exited = win32::wait(process.as_handle(), Some(Duration::from_secs(1)))
            .map_err(|err| format!("cannot wait for the command: {err}"))?;
        if exited {
            break;
        }
        if let Err(err) = check_dns_client(session) {
            drop(job.terminate(1));
            let _unused = wait_exit(process.as_handle())?;
            return Err(err);
        }
    }
    wait_exit(process.as_handle())
}

/// Runs the command as the run account.
pub(crate) fn run(config: &Config) -> Result<i32, String> {
    let mut session = Session {
        acl_paths: Vec::new(),
        created: false,
        dns_pid: 0,
        dns_port: None,
        engine: None,
        job: None,
        sid: Vec::new(),
        sid_text: String::new(),
        user: wide(&hermetic::windows_run_account(&config.name)),
    };
    let password = random_password()?;
    create_user(&mut session, &password)?;
    look_up_sid(&mut session)?;
    if !config.net {
        block_network(&mut session)?;
        deny_dns_client(&mut session)?;
    }
    if let Some(group) = &config.group {
        for target in [group.as_str(), HOST_GROUP] {
            add_member(
                &session.user,
                target,
                &format!("adding the account to {target}"),
            )?;
        }
    } else {
        for (path, mode) in acl_entries(config) {
            set_access(path, session.sid(), mode)?;
            session.acl_paths.push(path.clone());
        }
    }
    session.job = Some(
        JobObject::new(Limit::KillOnClose)
            .map_err(|err| format!("cannot create the job object: {err}"))?,
    );
    spawn(config, &session, &password)
}

fn acl_entries(config: &Config) -> impl Iterator<Item = (&String, i32)> {
    config
        .grants
        .iter()
        .map(|path| (path, GRANT_ACCESS))
        .chain(config.denies.iter().map(|path| (path, DENY_ACCESS)))
}

/// Creates the local group and grants its ACL entries.
pub(crate) fn setup_group(config: &Config) -> Result<i32, String> {
    let group = config.group.as_deref().ok_or("no group to set up")?;
    remove_stale_groups(config, group);
    let name = create_group(group)?;
    let applied = account_sid(&name).and_then(|sid| {
        let mut first = Ok(());
        for (path, mode, millis, result) in in_waves(config, &sid, set_access) {
            match result {
                Ok(()) => {
                    let kind = if mode == DENY_ACCESS { "deny" } else { "grant" };
                    println!("acl {kind} {path}: {millis}ms");
                }
                Err(err) if first.is_ok() => first = Err(err),
                Err(_) => {}
            }
        }
        first
    });
    if let Err(err) = applied {
        drop(teardown_group(config));
        return Err(err);
    }
    Ok(0)
}

fn create_group(group: &str) -> Result<Vec<u16>, String> {
    let name = wide(group);
    let mut info_name = name.clone();
    let info = LOCALGROUP_INFO_0 {
        lgrpi0_name: info_name.as_mut_ptr(),
    };
    // SAFETY: info is a valid LOCALGROUP_INFO_0 whose name outlives the call.
    let code = unsafe { NetLocalGroupAdd(null(), 0, core::ptr::from_ref(&info).cast(), null_mut()) };
    if code == ERROR_ACCESS_DENIED {
        return Err(
            "NetLocalGroupAdd failed with error 5: the user backend must run elevated (as administrator)"
                .to_owned(),
        );
    }
    if code != ERROR_ALIAS_EXISTS {
        check(code, &format!("creating the local group {group}"))?;
    }
    Ok(name)
}

/// Adds the host-wide deny entries for the configured paths.
pub(crate) fn ensure_host_denies(config: &Config) -> Result<i32, String> {
    with_acl_lock(HOST_DENIES_LOCK, || {
        let sid = account_sid(&create_group(HOST_GROUP)?)?;
        let list = host_deny_list();
        let mut listed = read_host_denies(&list);
        let mut pending = Vec::new();
        for path in &config.denies {
            let key = path_key(path);
            if listed.contains(&key) && has_explicit_deny(path, &sid)? {
                println!("acl deny {path}: present");
            } else if !pending.contains(path) {
                pending.push(path.clone());
            }
        }
        let pending_config = host_config(pending);
        let mut first = Ok(0);
        for (path, _, millis, result) in in_waves(&pending_config, &sid, set_access) {
            match result {
                Ok(()) => {
                    println!("acl deny {path}: {millis}ms");
                    let key = path_key(path);
                    if !listed.contains(&key) {
                        listed.push(key);
                    }
                    write_host_denies(&list, &listed)?;
                }
                Err(err) if first.is_ok() => first = Err(err),
                Err(_) => {}
            }
        }
        first
    })
}

/// Removes the host-wide deny entries for the configured paths.
pub(crate) fn remove_host_denies(config: &Config) -> Result<i32, String> {
    with_acl_lock(HOST_DENIES_LOCK, || {
        let sid = account_sid(&wide(HOST_GROUP))?;
        let list = host_deny_list();
        let mut listed = read_host_denies(&list);
        let mut failed = Vec::new();
        for (path, _, millis, result) in in_waves(config, &sid, revoke) {
            match result {
                Ok(()) => {
                    println!("acl revoke {path}: {millis}ms");
                    let key = path_key(path);
                    listed.retain(|have| *have != key);
                }
                Err(err) => failed.push(err),
            }
        }
        write_host_denies(&list, &listed)?;
        if failed.is_empty() {
            Ok(0)
        } else {
            Err(failed.join("; "))
        }
    })
}

fn host_config(denies: Vec<String>) -> Config {
    Config {
        mode: Mode::EnsureHostDenies,
        name: String::new(),
        backend: crate::args::Backend::User,
        net: false,
        group: Some(HOST_GROUP.to_owned()),
        grants: Vec::new(),
        denies,
        command: Vec::new(),
    }
}

fn host_deny_list() -> std::path::PathBuf {
    let data = std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
    std::path::Path::new(&data)
        .join("dx-hermetic")
        .join("host-denies.txt")
}

fn read_host_denies(list: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(list)
        .unwrap_or_default()
        .lines()
        .map(path_key)
        .filter(|key| !key.is_empty())
        .collect()
}

fn write_host_denies(list: &std::path::Path, keys: &[String]) -> Result<(), String> {
    let text: String = keys.iter().map(|key| format!("{key}\n")).collect();
    list.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| dx_atomic_fs::write_atomic(list, text.as_bytes()))
        .map_err(|err| format!("cannot write {}: {err}", list.display()))
}

/// Revokes the group's ACL entries and deletes the local group.
pub(crate) fn teardown_group(config: &Config) -> Result<i32, String> {
    let group = config.group.as_deref().ok_or("no group to tear down")?;
    let name = wide(group);
    let sid = account_sid(&name)?;
    let mut failed = Vec::new();
    for (path, _, millis, result) in in_waves(config, &sid, revoke) {
        match result {
            Ok(()) => println!("acl revoke {path}: {millis}ms"),
            Err(err) => failed.push(err),
        }
    }
    // SAFETY: name is a NUL-terminated wide string and null selects the local server.
    let code = unsafe { NetLocalGroupDel(null(), name.as_ptr()) };
    if let Err(err) = check(code, &format!("deleting the local group {group}")) {
        failed.push(err);
    }
    if failed.is_empty() {
        Ok(0)
    } else {
        Err(failed.join("; "))
    }
}

fn remove_group_entries(config: &Config, sid: &[u8]) -> Vec<String> {
    in_waves(config, sid, revoke)
        .into_iter()
        .filter_map(|(_, _, _, result)| result.err())
        .collect()
}

fn revoke(path: &str, sid: *mut c_void, _mode: i32) -> Result<(), String> {
    remove_access(path, sid)
}

type AclStep = fn(&str, *mut c_void, i32) -> Result<(), String>;

fn in_waves<'a>(
    config: &'a Config,
    sid: &[u8],
    step: AclStep,
) -> Vec<(&'a String, i32, u128, Result<(), String>)> {
    let entries: Vec<(&String, i32)> = acl_entries(config).collect();
    let paths: Vec<&str> = entries.iter().map(|(path, _)| path.as_str()).collect();
    let mut done: Vec<Option<(u128, Result<(), String>)>> = entries.iter().map(|_| None).collect();
    for wave in acl_waves(&paths) {
        std::thread::scope(|scope| {
            let threads: Vec<_> = wave
                .iter()
                .filter_map(|&at| {
                    let &(path, mode) = entries.get(at)?;
                    let mut own_sid = sid.to_vec();
                    let thread = scope.spawn(move || {
                        let start = Instant::now();
                        let result = step(path, own_sid.as_mut_ptr().cast(), mode);
                        (start.elapsed().as_millis(), result)
                    });
                    Some((at, path, thread))
                })
                .collect();
            for (at, path, thread) in threads {
                let outcome = thread
                    .join()
                    .unwrap_or_else(|_| (0, Err(format!("changing the ACL of {path} panicked"))));
                if let Some(slot) = done.get_mut(at) {
                    *slot = Some(outcome);
                }
            }
        });
    }
    entries
        .into_iter()
        .zip(done)
        .map(|((path, mode), outcome)| {
            let (millis, result) =
                outcome.unwrap_or_else(|| (0, Err(format!("{path} was in no ACL wave"))));
            (path, mode, millis, result)
        })
        .collect()
}

fn remove_stale_groups(config: &Config, own: &str) {
    let names = match local_groups() {
        Ok(names) => names,
        Err(err) => {
            eprintln!("appcontainer_run: warning: {err}");
            return;
        }
    };
    for group in stale_groups(&names, own, process_alive) {
        let name = wide(&group);
        let sid = match account_sid(&name) {
            Ok(sid) => sid,
            Err(err) => {
                eprintln!("appcontainer_run: warning: {err}");
                continue;
            }
        };
        let failed = remove_group_entries(config, &sid);
        if !failed.is_empty() {
            eprintln!(
                "appcontainer_run: warning: keeping the stale group {group}: {}",
                failed.join("; ")
            );
            continue;
        }
        // SAFETY: name is a NUL-terminated wide string and null selects the local server.
        let code = unsafe { NetLocalGroupDel(null(), name.as_ptr()) };
        if let Err(err) = check(code, &format!("deleting the stale local group {group}")) {
            eprintln!("appcontainer_run: warning: {err}");
        }
    }
}

fn local_groups() -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut resume: usize = 0;
    loop {
        let mut buffer = NetBuffer(null_mut());
        let (mut read, mut total) = (0u32, 0u32);
        // SAFETY: buffer, read, total and resume are valid out-pointers.
        let code = unsafe {
            NetLocalGroupEnum(
                null(),
                0,
                &raw mut buffer.0,
                MAX_PREFERRED_LENGTH,
                &raw mut read,
                &raw mut total,
                &raw mut resume,
            )
        };
        if !buffer.0.is_null() && (code == 0 || code == ERROR_MORE_DATA) {
            // SAFETY: buffer holds read LOCALGROUP_INFO_0 entries written by NetLocalGroupEnum.
            let entries = unsafe {
                core::slice::from_raw_parts(buffer.0.cast::<c_void>().cast::<LOCALGROUP_INFO_0>(), read as usize)
            };
            for entry in entries {
                // SAFETY: each lgrpi0_name is a NUL-terminated string inside the enum buffer.
                let name = unsafe { wide_text(entry.lgrpi0_name) };
                names.push(name);
            }
        }
        if code != ERROR_MORE_DATA {
            check(code, "listing the local groups")?;
            return Ok(names);
        }
    }
}

fn process_alive(pid: u32) -> bool {
    match win32::open(pid, win32::Access::Wait) {
        Ok(process) => win32::is_running(process.as_handle()).unwrap_or(true),
        Err(err) => err.raw_os_error() != Some(ERROR_INVALID_PARAMETER.cast_signed()),
    }
}

fn read_acl(path: &str) -> Result<(*mut ACL, LocalMem<c_void>), String> {
    let mut acl: *mut ACL = null_mut();
    let mut descriptor = LocalMem::null();
    check(
        // SAFETY: wide(path) outlives the call and acl and descriptor are valid out-pointers.
        unsafe {
            GetNamedSecurityInfoW(
                wide(path).as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &raw mut acl,
                null_mut(),
                descriptor.out(),
            )
        },
        &format!("reading the ACL of {path}"),
    )?;
    Ok((acl, descriptor))
}

fn own_entries(acl: *mut ACL, sid: *const c_void) -> Vec<(u32, u8)> {
    let mut found = Vec::new();
    if acl.is_null() {
        return found;
    }
    // SAFETY: acl was checked non-null and points to a valid ACL header.
    for index in (0..u32::from(unsafe { (*acl).AceCount })).rev() {
        let mut ace: *mut c_void = null_mut();
        // SAFETY: acl is valid, index is below AceCount and ace is a valid out-pointer.
        if unsafe { GetAce(acl, index, &raw mut ace) } == 0 {
            continue;
        }
        let allowed = ace.cast::<ACCESS_ALLOWED_ACE>();
        // SAFETY: GetAce returned a valid ACE pointer, which starts with an ACE header.
        let header = unsafe { (*allowed).Header };
        if matches!(
            header.AceType,
            ACCESS_ALLOWED_ACE_TYPE | ACCESS_DENIED_ACE_TYPE
        ) && u32::from(header.AceFlags) & INHERITED_ACE == 0
            && {
                // SAFETY: GetAce returned a valid ACE pointer, so SidStart addresses a field of it.
                let sid_start = unsafe { &raw mut (*allowed).SidStart };
                // SAFETY: ace has a SID at SidStart and sid points to a valid SID.
                unsafe { EqualSid(sid_start.cast(), sid.cast_mut()) }
            } != 0
        {
            found.push((index, header.AceType));
        }
    }
    found
}

fn has_explicit_deny(path: &str, sid: &[u8]) -> Result<bool, String> {
    let (acl, _descriptor) = read_acl(path)?;
    Ok(own_entries(acl, sid.as_ptr().cast())
        .iter()
        .any(|(_, kind)| *kind == ACCESS_DENIED_ACE_TYPE))
}

/// `REVOKE_ACCESS` keeps the deny entries, so it cannot undo a `DENY_ACCESS`.
fn remove_access(path: &str, sid: *mut c_void) -> Result<(), String> {
    with_acl_lock(&path_lock_name(path), || remove_access_locked(path, sid))
}

fn remove_access_locked(path: &str, sid: *mut c_void) -> Result<(), String> {
    remove_entries(path, sid, true)
}

fn remove_entries(path: &str, sid: *mut c_void, tree: bool) -> Result<(), String> {
    let (acl, descriptor) = read_acl(path)?;
    let mut removed = false;
    for (index, _) in own_entries(acl, sid) {
        // SAFETY: acl is valid and index came from own_entries on it.
        if unsafe { DeleteAce(acl, index) } != 0 {
            removed = true;
        }
    }

    if !removed {
        Ok(())
    } else if tree {
        write_acl(path, descriptor.get(), acl, &|below| {
            remove_entries(below, sid, false)
        })
    } else {
        write_acl_here(path, descriptor.get(), acl)
    }
}
