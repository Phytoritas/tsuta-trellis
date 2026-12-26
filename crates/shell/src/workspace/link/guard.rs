//! Who may talk to us. Only programs of the same user that are not less trusted than usual ones.

use crate::text::{taken_local, wide};
use crate::windows::Process;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR, Result};

/// The trust Windows gives a usual program of the user.
const USUAL: u32 = 0x2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    /// The user as Windows writes it, S-1-5-21 and so on.
    pub user: String,
    /// How far Windows trusts the program.
    pub trust: u32,
}

impl Identity {
    pub fn own() -> Result<Identity> {
        Identity::of(unsafe { GetCurrentProcess() })
    }

    pub fn of_process(process: u32) -> Option<Identity> {
        Process::open(process).and_then(|process| Identity::of(process.0).ok())
    }

    pub(crate) fn of(process: HANDLE) -> Result<Identity> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
            let read = Identity::read(token);
            let _ = CloseHandle(token);
            read
        }
    }

    unsafe fn read(token: HANDLE) -> Result<Identity> {
        unsafe {
            let user = about(token, TokenUser)?;
            let mut letters = PWSTR::null();
            ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut letters)?;
            let label = about(token, TokenIntegrityLevel)?;
            let level = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            let last = u32::from(*GetSidSubAuthorityCount(level)).saturating_sub(1);
            Ok(Identity {
                user: taken_local(letters).unwrap_or_default(),
                trust: *GetSidSubAuthority(level, last),
            })
        }
    }

    /// Whether this program may talk to a program of ours.
    pub fn is_welcome(&self, own: &Identity) -> bool {
        self.user == own.user && self.trust >= own.trust.min(USUAL)
    }
}

/// Room for a structure of Windows with everything it points to, on a border of eight bytes.
fn about(token: HANDLE, what: TOKEN_INFORMATION_CLASS) -> Result<Vec<u64>> {
    unsafe {
        let mut size = 0;
        let _ = GetTokenInformation(token, what, None, 0, &mut size);
        let mut room = vec![0u64; (size as usize).div_ceil(8).max(1)];
        GetTokenInformation(token, what, Some(room.as_mut_ptr().cast()), size, &mut size)?;
        Ok(room)
    }
}

/// Rules for the pipe, enforced by Windows itself. The user gets everything, and nobody else gets anything,
/// also no program of the same user with less trust.
pub(super) struct Rules(PSECURITY_DESCRIPTOR);

impl Rules {
    pub fn only(user: &str) -> Result<Rules> {
        let text = wide(format!("D:P(A;;GA;;;{user})S:(ML;;NWNRNX;;;ME)"));
        let mut rules = PSECURITY_DESCRIPTOR::default();
        let text = PCWSTR(text.as_ptr());
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text,
                SDDL_REVISION_1,
                &mut rules,
                None,
            )
        }?;
        Ok(Rules(rules))
    }

    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for Rules {
    fn drop(&mut self) {
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_user_with_usual_trust_is_welcome() {
        let own = Identity {
            user: "S-1-5-21-1".into(),
            trust: USUAL,
        };
        let with = |user: &str, trust| Identity {
            user: user.into(),
            trust,
        };
        assert!(own.is_welcome(&own));
        assert!(with("S-1-5-21-1", 0x3000).is_welcome(&own));
        assert!(!with("S-1-5-21-1", 0x1000).is_welcome(&own));
        assert!(!with("S-1-5-21-2", USUAL).is_welcome(&own));
        assert!(own.is_welcome(&with("S-1-5-21-1", 0x3000)));
    }

    #[test]
    fn this_program_knows_itself() {
        let own = Identity::own().unwrap();
        assert!(own.user.starts_with("S-1-5-"));
        assert!(own.trust >= USUAL);
        assert_eq!(Identity::of_process(std::process::id()), Some(own.clone()));
        assert!(Rules::only(&own.user).is_ok());
        assert!(Rules::only("nobody").is_err());
    }
}
