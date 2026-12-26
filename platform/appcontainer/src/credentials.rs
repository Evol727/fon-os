//! User-scoped DPAPI. The endpoint is additional entropy, so swapping a
//! credential onto another destination in a settings file won't decrypt it.
use super::{check, io, null, null_mut};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

pub fn seal(secret: &[u8], endpoint: &[u8]) -> io::Result<Vec<u8>> {
    transform(secret, endpoint, true)
}

pub fn open(blob: &[u8], endpoint: &[u8]) -> io::Result<Vec<u8>> {
    transform(blob, endpoint, false)
}

fn transform(data: &[u8], endpoint: &[u8], seal: bool) -> io::Result<Vec<u8>> {
    fn input(bytes: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
        if bytes.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(CRYPT_INTEGER_BLOB {
            cbData: bytes
                .len()
                .try_into()
                .map_err(|_| io::ErrorKind::InvalidInput)?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    }
    let data = input(data)?;
    let entropy = input(endpoint)?;
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: both inputs remain live and are read-only for the duration of
    // the call. On success DPAPI allocates cbData bytes, released by LocalFree.
    unsafe {
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        check(if seal {
            CryptProtectData(&data, null(), &entropy, null(), null(), flags, &mut out)
        } else {
            CryptUnprotectData(&data, null_mut(), &entropy, null(), null(), flags, &mut out)
        })?;
        if out.pbData.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = bytes.to_vec();
        bytes.fill(0);
        LocalFree(out.pbData.cast());
        Ok(copy)
    }
}
