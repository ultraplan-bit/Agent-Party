//! Protect a newly created runtime directory before writing any credentials.
use std::path::Path;

pub(super) fn restrict(path: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|_| "Cannot inspect the new CPA runtime directory")?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("CPA runtime directory must be a new regular directory".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("CPA runtime directory must not be a reparse point".into());
        }
    }
    if std::fs::read_dir(path)
        .map_err(|_| "Cannot inspect the new CPA runtime directory")?
        .next()
        .is_some()
    {
        return Err("CPA runtime permissions can only be set on a new empty directory".into());
    }
    #[cfg(windows)]
    windows::restrict(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "Cannot make the CPA runtime directory private")?;
    }
    Ok(())
}

/// Ensure a persistent private directory exists with owner-only permissions.
/// Newly created directories are restricted immediately while empty; existing
/// directories are verified to be regular (non-symlink, non-reparse-point).
pub(super) fn ensure_private_dir(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err("CPA private directory must be a regular directory".into());
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x400 != 0 {
                    return Err("CPA private directory must not be a reparse point".into());
                }
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o077 != 0 {
                    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
                        .map_err(|_| "Cannot restrict existing CPA private directory")?;
                }
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Create CPA parent directory: {e}"))?;
            }
            std::fs::create_dir(path).map_err(|e| format!("Create CPA private directory: {e}"))?;
            restrict(path)
        }
        Err(_) => Err("Cannot inspect the CPA private directory".into()),
    }
}

#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                GetNamedSecurityInfoW, SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
            },
            GetAce, GetSecurityDescriptorControl, GetSecurityDescriptorDacl, GetTokenInformation,
            TokenUser, ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION,
            PROTECTED_DACL_SECURITY_INFORMATION, SE_DACL_PROTECTED, TOKEN_QUERY,
        },
        Storage::FileSystem::FILE_ALL_ACCESS,
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            // SAFETY: this handle was returned by OpenProcessToken and is owned here.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    struct LocalMemory(*mut c_void);
    impl Drop for LocalMemory {
        fn drop(&mut self) {
            // SAFETY: Windows allocated these SID/descriptor buffers with LocalAlloc.
            unsafe {
                LocalFree(self.0);
            }
        }
    }

    fn error(operation: &str) -> String {
        format!("{operation}: {}", std::io::Error::last_os_error())
    }

    fn sid_string(sid: *mut c_void) -> Result<String, String> {
        let mut text = ptr::null_mut();
        // SAFETY: the caller supplies a SID from a valid Windows token or ACL.
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
            return Err(error("Read CPA runtime user SID"));
        }
        let _text = LocalMemory(text.cast());
        let mut length = 0;
        // SAFETY: ConvertSidToStringSidW returns a null-terminated allocated UTF-16 string.
        unsafe {
            while *text.add(length) != 0 {
                length += 1;
            }
            String::from_utf16(std::slice::from_raw_parts(text, length))
                .map_err(|_| "Invalid CPA runtime user SID".into())
        }
    }

    fn current_user_sid() -> Result<String, String> {
        let mut token = ptr::null_mut();
        // SAFETY: GetCurrentProcess returns a pseudo handle; only the returned token is closed.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(error("Read CPA runtime process token"));
        }
        let token = Token(token);
        let mut needed = 0;
        // SAFETY: the first call requests the buffer size and writes no token data.
        unsafe {
            GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut needed);
        }
        if needed == 0 || needed > 65_536 {
            return Err("Invalid CPA runtime token size".into());
        }
        // usize storage keeps the TOKEN_USER and its SID correctly aligned.
        let mut storage = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
        // SAFETY: storage is aligned and contains at least needed writable bytes.
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                storage.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } == 0
        {
            return Err(error("Read CPA runtime user token"));
        }
        // SAFETY: a successful TokenUser query returns TOKEN_USER at the beginning of storage.
        let user = unsafe {
            &*storage
                .as_ptr()
                .cast::<windows_sys::Win32::Security::TOKEN_USER>()
        };
        sid_string(user.User.Sid)
    }

    fn wide_path(path: &Path) -> Result<Vec<u16>, String> {
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err("Invalid CPA runtime directory path".into());
        }
        wide.push(0);
        Ok(wide)
    }

    fn set_dacl(path: &Path, sddl: &str) -> Result<(), String> {
        let path = wide_path(path)?;
        let text: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
        let mut descriptor = ptr::null_mut();
        // SAFETY: text is null-terminated, output is owned and freed below.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(error("Build private CPA runtime permissions"));
        }
        let _descriptor = LocalMemory(descriptor);
        let mut present = 0;
        let mut defaulted = 0;
        let mut dacl = ptr::null_mut();
        // SAFETY: descriptor is valid for this scope.
        if unsafe { GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) }
            == 0
            || present == 0
            || dacl.is_null()
        {
            return Err("Private CPA runtime permissions have no DACL".into());
        }
        // SAFETY: only this new directory's DACL is changed. Protected disables parent inheritance;
        // OI/CI entries propagate solely to new runtime files and child directories.
        let result = unsafe {
            SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl,
                ptr::null(),
            )
        };
        if result != 0 {
            return Err(format!(
                "Set private CPA runtime permissions: {}",
                std::io::Error::from_raw_os_error(result as i32)
            ));
        }
        Ok(())
    }

    fn verify(path: &Path, user: &str, directory: bool) -> Result<(), String> {
        let path = wide_path(path)?;
        let mut descriptor = ptr::null_mut();
        let mut dacl: *mut ACL = ptr::null_mut();
        // SAFETY: output descriptor owns dacl and remains alive until validation completes.
        let result = unsafe {
            GetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut descriptor,
            )
        };
        if result != 0 {
            return Err(format!(
                "Verify private CPA runtime permissions: {}",
                std::io::Error::from_raw_os_error(result as i32)
            ));
        }
        let _descriptor = LocalMemory(descriptor);
        if dacl.is_null() {
            return Err("CPA runtime directory has unrestricted access".into());
        }
        let mut control = 0;
        let mut revision = 0;
        // SAFETY: descriptor and dacl were returned successfully by Windows.
        if unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) } == 0
            || (directory && control & SE_DACL_PROTECTED == 0)
            || unsafe { (*dacl).AceCount } != 2
        {
            return Err("CPA runtime permissions could not be restricted".into());
        }
        let mut found_user = false;
        let mut found_system = false;
        for index in 0..2 {
            let mut raw = ptr::null_mut();
            // SAFETY: index is within the verified ACE count.
            if unsafe { GetAce(dacl, index, &mut raw) } == 0 {
                return Err(error("Verify CPA runtime access entry"));
            }
            // SAFETY: every ACE begins with ACE_HEADER, regardless of its concrete type.
            let header = unsafe { &*raw.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
            if header.AceType != 0 // ACCESS_ALLOWED_ACE_TYPE
                || usize::from(header.AceSize) < std::mem::size_of::<ACCESS_ALLOWED_ACE>()
                || (directory && header.AceFlags != 3)
            {
                // OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE; no inherited entries
                return Err("Unexpected CPA runtime access entry".into());
            }
            // SAFETY: the header type and size were checked before creating this reference.
            let ace = unsafe { &*raw.cast::<ACCESS_ALLOWED_ACE>() };
            if ace.Mask != FILE_ALL_ACCESS {
                return Err("Incomplete CPA runtime file access".into());
            }
            let sid = std::ptr::addr_of!(ace.SidStart).cast_mut().cast();
            let value = sid_string(sid)?;
            if value == user {
                found_user = true;
            } else if value != "S-1-5-18" {
                return Err("CPA runtime permissions include another user or group".into());
            }
            if value == "S-1-5-18" {
                found_system = true;
            }
        }
        if !found_user || !found_system {
            return Err("Incomplete CPA runtime permissions".into());
        }
        Ok(())
    }

    pub(super) fn restrict(path: &Path) -> Result<(), String> {
        let user = current_user_sid()?;
        set_dacl(path, &format!("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)"))?;
        verify(path, &user, true)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn removes_inherited_access_before_writing_and_keeps_user_access() {
            let root = tempfile::tempdir().unwrap();
            // Only this generated test parent grants broad inheritance; never alter TEMP itself.
            set_dacl(root.path(), "D:P(A;OICI;FA;;;WD)").unwrap();
            let runtime = root.path().join("runtime");
            std::fs::create_dir(&runtime).unwrap();
            let user = current_user_sid().unwrap();
            assert!(verify(&runtime, &user, true).is_err());
            super::super::restrict(&runtime).unwrap();
            verify(&runtime, &user, true).unwrap();
            let config = runtime.join("config.yaml");
            std::fs::write(&config, "synthetic-test-content").unwrap();
            assert_eq!(
                std::fs::read_to_string(&config).unwrap(),
                "synthetic-test-content"
            );
            verify(&config, &user, false).unwrap();
            assert!(super::super::restrict(&runtime).is_err());
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn restricts_new_directory_and_rejects_existing_contents() {
        let directory = tempfile::tempdir().unwrap();
        restrict(directory.path()).unwrap();
        assert_eq!(
            std::fs::metadata(directory.path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        std::fs::write(directory.path().join("content"), "synthetic").unwrap();
        assert!(restrict(directory.path()).is_err());
    }
}
