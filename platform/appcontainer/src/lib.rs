//! Minimal Win32 boundary for a one-shot, offline AppContainer.
//! The caller owns the scratch directory and must wait for the job before
//! inspecting its contents. Never grant the SID access to the real workspace.
#![cfg(windows)]

pub mod credentials;

use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    path::Path,
    process::{Command, ExitStatus},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{
        Authorization::*,
        Cryptography::*,
        Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile},
        *,
    },
    Storage::FileSystem::*,
    System::{JobObjects::*, Pipes::CreatePipe, Threading::*},
};

/// The low ten bits of a LANGID hold the primary language (LANG_CHINESE = 4).
pub fn chinese_display_language() -> bool {
    // SAFETY: GetUserDefaultUILanguage takes no parameters and returns a LANGID.
    let lang = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    lang & 0x03ff == 4
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn win32(error: u32) -> io::Result<()> {
    if error != 0 {
        Err(io::Error::from_raw_os_error(error as i32))
    } else {
        Ok(())
    }
}

fn wide(value: &OsStr) -> io::Result<Vec<u16>> {
    let mut s: Vec<u16> = value.encode_wide().collect();
    if s.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    s.push(0);
    Ok(s)
}

pub struct Container(PSID, Vec<u16>);

impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY: we own this newly created profile, its name and returned SID.
        unsafe {
            DeleteAppContainerProfile(self.1.as_ptr());
            FreeSid(self.0);
        }
    }
}

impl Container {
    pub fn new() -> io::Result<Self> {
        let mut random = [0_u8; 16];
        let mut sid = null_mut();
        // SAFETY: the random buffer has the specified length. The terminated
        // name lives through the call, which allocates the SID on success.
        unsafe {
            let status = BCryptGenRandom(
                null_mut(),
                random.as_mut_ptr(),
                16,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            );
            if status < 0 {
                return Err(io::Error::from_raw_os_error(status));
            }
            let name = wide(format!("mOne.{:032x}", u128::from_le_bytes(random)).as_ref())?;
            let result = CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &mut sid,
            );
            if result < 0 {
                return Err(io::Error::other(format!(
                    "CreateAppContainerProfile: {result:#x}"
                )));
            }
            Ok(Self(sid, name))
        }
    }

    /// Add the package ACE only to a newly created, empty directory.
    pub fn create_dir(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir(dir)?;
        let path = wide(dir.as_os_str())?;
        let mut old = null_mut();
        let mut new = null_mut();
        let mut sd = null_mut();
        let mut entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_GENERIC_READ
                | FILE_GENERIC_WRITE
                | FILE_GENERIC_EXECUTE
                | DELETE,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            // SAFETY: BuildTrusteeWithSidW initializes the empty trustee below.
            Trustee: unsafe { std::mem::zeroed() },
        };
        // SAFETY: old is borrowed from sd, self owns the trustee SID, and
        // SetNamedSecurityInfoW copies the ACL before both allocations are freed.
        unsafe {
            BuildTrusteeWithSidW(&mut entry.Trustee, self.0);
            win32(GetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut old,
                null_mut(),
                &mut sd,
            ))?;
            let result = SetEntriesInAclW(1, &entry, old, &mut new);
            LocalFree(sd);
            win32(result)?;
            let result = SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new,
                null(),
            );
            LocalFree(new.cast());
            win32(result)
        }
    }

    pub fn create_temp(&self, dir: &Path) -> io::Result<()> {
        self.create_dir(dir)?;
        // Windows rewrites TEMP inside the AppContainer relative to LOCALAPPDATA.
        let name = String::from_utf16_lossy(&self.1[..self.1.len() - 1]).to_ascii_lowercase();
        fs::create_dir_all(dir.join("Packages").join(name).join("AC/Temp"))
    }
}

// Quote arguments using the Windows CRT rules. No shell or
// interpreter is inserted between the requested executable and its arguments.
fn command_line(cmd: &Command) -> io::Result<Vec<u16>> {
    let mut line = String::new();
    for arg in std::iter::once(cmd.get_program()).chain(cmd.get_args()) {
        let arg = arg.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        if !line.is_empty() {
            line.push(' ');
        }
        if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
            line.push_str(arg);
            continue;
        }
        line.push('"');
        let mut slashes = 0;
        for ch in arg.chars() {
            if ch == '\\' {
                slashes += 1;
                continue;
            }
            if ch == '"' {
                slashes = slashes * 2 + 1;
            }
            line.extend(std::iter::repeat_n('\\', slashes));
            slashes = 0;
            line.push(ch);
        }
        line.extend(std::iter::repeat_n('\\', slashes * 2));
        line.push('"');
    }
    wide(line.as_ref())
}

fn pipe() -> io::Result<(File, File)> {
    let mut read = null_mut();
    let mut write = null_mut();
    // SAFETY: CreatePipe returns a newly owned pair of synchronous handles.
    unsafe {
        check(CreatePipe(&mut read, &mut write, null(), 0))?;
        Ok((File::from_raw_handle(read), File::from_raw_handle(write)))
    }
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: these Win32 integer and pointer fields default to zero.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
    limits.BasicLimitInformation.ActiveProcessLimit = 128;
    // SAFETY: an unnamed, non-inheritable job. The information class matches
    // the layout and size of limits. The handle is closed on every error path.
    unsafe {
        let handle = CreateJobObjectW(null(), null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let owned = OwnedHandle::from_raw_handle(handle);
        check(SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ))?;
        Ok(owned)
    }
}

/// Contain the lifetime of a local CLI and its descendants. This does not
/// change its permissions. Attach before sending any task through stdin.
pub struct ProcessGroup(OwnedHandle);

impl ProcessGroup {
    pub fn track(child: &std::process::Child) -> io::Result<Self> {
        let group = job()?;
        // SAFETY: both handles are live and remain owned across the call.
        unsafe {
            check(AssignProcessToJobObject(
                group.as_raw_handle(),
                child.as_raw_handle(),
            ))?
        };
        Ok(Self(group))
    }

    pub fn finish(&self) -> io::Result<()> {
        let handle = self.0.as_raw_handle();
        // SAFETY: the handle is our private job. Query the matching fixed-size
        // structure before allowing the parent to import any changed files.
        unsafe {
            check(TerminateJobObject(handle, 1))?;
            for _ in 0..200 {
                let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
                check(QueryInformationJobObject(
                    handle,
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    size_of_val(&info) as u32,
                    null_mut(),
                ))?;
                if info.ActiveProcesses == 0 {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

pub struct Child {
    job: OwnedHandle,
    process: OwnedHandle,
    _profile: Container,
}

impl Container {
    /// Only the three pipe ends are inherited. No capabilities (including
    /// network capabilities) are requested. Assign the job at process creation
    /// so even an immediately spawned descendant belongs to it.
    pub fn spawn(self, cmd: &Command) -> io::Result<(Child, File, File)> {
        let exe = wide(cmd.get_program())?;
        let mut line = command_line(cmd)?;
        let cwd = wide(
            cmd.get_current_dir()
                .ok_or(io::ErrorKind::InvalidInput)?
                .as_os_str(),
        )?;
        let mut env = Vec::new();
        for (name, value) in cmd.get_envs() {
            if let Some(value) = value {
                let mut pair = name.to_owned();
                pair.push("=");
                pair.push(value);
                env.extend(wide(&pair)?);
            }
        }
        env.extend([0, 0]);
        let job = job()?;
        let (input, eof) = pipe()?;
        drop(eof);
        let (out, stdout) = pipe()?;
        let (err, stderr) = pipe()?;
        let handles = [
            input.as_raw_handle(),
            stdout.as_raw_handle(),
            stderr.as_raw_handle(),
        ];
        let jobs = [job.as_raw_handle()];
        let caps = SECURITY_CAPABILITIES {
            AppContainerSid: self.0,
            Capabilities: null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        };
        let mut size = 0;
        // SAFETY: Win32 uses null handles/pointers and zero flags as defaults.
        let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        [
            startup.StartupInfo.hStdInput,
            startup.StartupInfo.hStdOutput,
            startup.StartupInfo.hStdError,
        ] = handles;
        // SAFETY: POD output structure written by CreateProcessW.
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the aligned buffer is sized by Windows. Attribute values,
        // pipe handles, SID, environment and writable command line stay alive
        // through CreateProcessW and deletion of the attribute list.
        unsafe {
            for handle in handles {
                check(SetHandleInformation(
                    handle,
                    HANDLE_FLAG_INHERIT,
                    HANDLE_FLAG_INHERIT,
                ))?;
            }
            InitializeProcThreadAttributeList(null_mut(), 3, 0, &mut size);
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = buf.as_mut_ptr().cast();
            check(InitializeProcThreadAttributeList(list, 3, 0, &mut size))?;
            let result = (|| {
                for (key, data, len) in [
                    (
                        PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                        (&raw const caps).cast(),
                        size_of_val(&caps),
                    ),
                    (
                        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                        handles.as_ptr().cast(),
                        size_of_val(&handles),
                    ),
                    (
                        PROC_THREAD_ATTRIBUTE_JOB_LIST,
                        jobs.as_ptr().cast(),
                        size_of_val(&jobs),
                    ),
                ] {
                    check(UpdateProcThreadAttribute(
                        list,
                        0,
                        key as usize,
                        data,
                        len,
                        null_mut(),
                        null(),
                    ))?;
                }
                startup.lpAttributeList = list;
                check(CreateProcessW(
                    exe.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                    env.as_ptr().cast(),
                    cwd.as_ptr(),
                    &startup.StartupInfo,
                    &mut pi,
                ))
            })();
            DeleteProcThreadAttributeList(list);
            result?;
            CloseHandle(pi.hThread);
            let process = OwnedHandle::from_raw_handle(pi.hProcess);
            Ok((
                Child {
                    job,
                    process,
                    _profile: self,
                },
                out,
                err,
            ))
        }
    }
}

impl Child {
    pub fn terminate(&self) -> io::Result<()> {
        // SAFETY: the owned handle refers to this run's private job only.
        unsafe { check(TerminateJobObject(self.job.as_raw_handle(), 124))? };
        while self.try_wait()?.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Ok(())
    }

    pub fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        let process = self.process.as_raw_handle();
        let job = self.job.as_raw_handle();
        let mut status = 0;
        // SAFETY: integer-only Win32 output structure.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: both handles are owned and valid for this borrow. Wait
        // for *all* writers to stop before the caller examines any files.
        unsafe {
            match WaitForSingleObject(process, 0) {
                WAIT_TIMEOUT => return Ok(None),
                WAIT_OBJECT_0 => (),
                _ => return Err(io::Error::last_os_error()),
            }
            check(GetExitCodeProcess(process, &mut status))?;
            check(TerminateJobObject(job, 1))?;
            check(QueryInformationJobObject(
                job,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                null_mut(),
            ))?;
        }
        Ok((info.ActiveProcesses == 0).then(|| ExitStatus::from_raw(status)))
    }
}

pub fn single_link(path: &Path) -> io::Result<bool> {
    let file = File::open(path)?;
    // SAFETY: integer-only Win32 output structure.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: file outlives the call and info is a valid output buffer.
    unsafe {
        check(GetFileInformationByHandle(file.as_raw_handle(), &mut info))?;
    }
    Ok(info.nNumberOfLinks == 1)
}
