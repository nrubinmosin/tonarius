//! For tests: Windows' own part of OneDrive, on a folder of the test's. Its files
//! are not on the PC until something reads them.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows::core::{GUID, HSTRING, PCWSTR};
use windows::Wdk::Storage::FileSystem::RtlSetThreadPlaceholderCompatibilityMode;
use windows::Win32::Storage::CloudFilters::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_BASIC_INFO, FILE_FLAGS_AND_ATTRIBUTES};

/// How often anything was fetched, by all tests.
pub(crate) static FETCHED: AtomicUsize = AtomicUsize::new(0);
/// The last change of every one of them.
pub(crate) const TIME: i64 = 134_000_000_000_000_000;
pub(crate) const PLAIN: u8 = b'z';
/// The identities of files the provider has a newer version of when it is asked
/// for them: one of twice the size, one of the same.
pub(crate) const LONGER: u8 = 2;
pub(crate) const NEWER: u8 = 3;
const KEY: &[u8] = b"-----BEGIN PRIVATE KEY-----\n";

/// How this thread sees such files until it is dropped: as the reparse points
/// they are, or as plain files. Windows picks one for each program, and may
/// pick another for Tonarius one day, so the tests go through both. One test at a
/// time: from `Root::connect` to its end the whole process sees them as they are,
/// whatever a thread asked for.
pub(crate) struct View(i8, #[allow(dead_code)] MutexGuard<'static, ()>);

impl View {
    pub(crate) fn new(as_they_are: bool) -> Self {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        // PHCM_EXPOSE_PLACEHOLDERS and PHCM_DISGUISE_PLACEHOLDER.
        // SAFETY: it sets a mode of this thread.
        let before = unsafe { RtlSetThreadPlaceholderCompatibilityMode(if as_they_are { 2 } else { 1 }) };
        assert!(before >= 0);
        Self(before, one)
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: as in `new`.
        unsafe { RtlSetThreadPlaceholderCompatibilityMode(self.0) };
    }
}

/// Gives a file what it is made of, by the first byte of its identity.
unsafe extern "system" fn fetch(info: *const CF_CALLBACK_INFO, wanted: *const CF_CALLBACK_PARAMETERS) {
    FETCHED.fetch_add(1, Ordering::SeqCst);
    // SAFETY: Windows calls this with both, of this kind, live through the call.
    let (info, wanted) = unsafe { (&*info, &(*wanted).Anonymous.FetchData) };
    // SAFETY: the identity `placeholder` gave, of one byte.
    let identity = unsafe { *info.FileIdentity.cast::<u8>() };
    let mut operation = CF_OPERATION_INFO {
        StructSize: size_of::<CF_OPERATION_INFO>() as u32,
        Type: CF_OPERATION_TYPE_TRANSFER_DATA,
        ConnectionKey: info.ConnectionKey,
        TransferKey: info.TransferKey,
        RequestKey: info.RequestKey,
        ..Default::default()
    };
    let mut parameters = CF_OPERATION_PARAMETERS { ParamSize: size_of::<CF_OPERATION_PARAMETERS>() as u32, ..Default::default() };
    if [LONGER, NEWER].contains(&identity) {
        // Windows asks again, for the file as it is told to be here.
        let size = if identity == LONGER { info.FileSize * 2 } else { info.FileSize };
        let (newer, plain) = (metadata(TIME + 10_000_000, size, FILE_ATTRIBUTE_NORMAL), [0u8]);
        operation.Type = CF_OPERATION_TYPE_RESTART_HYDRATION;
        parameters.Anonymous.RestartHydration.FsMetadata = &newer;
        parameters.Anonymous.RestartHydration.FileIdentity = plain.as_ptr().cast();
        parameters.Anonymous.RestartHydration.FileIdentityLength = 1;
        // SAFETY: the structs and what they point at outlive the call.
        unsafe { CfExecute(&operation, &mut parameters) }.unwrap();
        return;
    }
    let mut bytes = vec![PLAIN; info.FileSize as usize];
    if identity == 1 {
        bytes[..KEY.len()].copy_from_slice(KEY);
    }
    let (from, length) = (wanted.RequiredFileOffset, wanted.RequiredLength);
    parameters.Anonymous.TransferData =
        CF_OPERATION_PARAMETERS_0_0 { Buffer: bytes[from as usize..].as_ptr().cast(), Offset: from, Length: length, ..Default::default() };
    // SAFETY: the structs and the bytes outlive the call.
    unsafe { CfExecute(&operation, &mut parameters) }.unwrap();
}

pub(crate) struct Root(HSTRING, Option<CF_CONNECTION_KEY>);

impl Root {
    /// None where this Windows has no such files, which says so.
    pub(crate) fn new(folder: &Path) -> Option<Self> {
        let (name, identity) = (HSTRING::from("Tonarius test"), [0u8]);
        let registration = CF_SYNC_REGISTRATION {
            StructSize: size_of::<CF_SYNC_REGISTRATION>() as u32,
            ProviderName: PCWSTR(name.as_ptr()),
            ProviderVersion: PCWSTR(name.as_ptr()),
            SyncRootIdentity: identity.as_ptr().cast(),
            SyncRootIdentityLength: 1,
            ProviderId: GUID::from_u128(0x6c75_6e61_7465_7374_0000_0000_0000_0001),
            ..Default::default()
        };
        let mut policies = CF_SYNC_POLICIES { StructSize: size_of::<CF_SYNC_POLICIES>() as u32, ..Default::default() };
        policies.Hydration.Primary = CF_HYDRATION_POLICY_FULL;
        policies.Population.Primary = CF_POPULATION_POLICY_FULL;
        let folder = HSTRING::from(folder);
        let flags = CF_REGISTER_FLAG_DISABLE_ON_DEMAND_POPULATION_ON_ROOT | CF_REGISTER_FLAG_MARK_IN_SYNC_ON_ROOT;
        // SAFETY: the structs and what they point at outlive the call.
        if let Err(why) = unsafe { CfRegisterSyncRoot(&folder, &registration, &policies, flags) } {
            println!("NOT CHECKED: this Windows keeps no cloud files: {why}");
            return None;
        }
        Some(Self(folder, None))
    }

    /// From here on its files can be fetched.
    pub(crate) fn connect(&mut self) {
        let callbacks = [
            CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_FETCH_DATA, Callback: Some(fetch) },
            CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_NONE, Callback: None },
        ];
        // SAFETY: a list that ends with its end mark; `fetch` is there for good.
        self.1 = Some(unsafe { CfConnectSyncRoot(&self.0, callbacks.as_ptr(), None, CF_CONNECT_FLAG_NONE) }.unwrap());
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        // SAFETY: what `new` registered and `connect` connected.
        unsafe {
            if let Some(key) = self.1.take() {
                let _ = CfDisconnectSyncRoot(key);
            }
            let _ = CfUnregisterSyncRoot(&self.0);
        }
    }
}

fn metadata(time: i64, size: i64, attributes: FILE_FLAGS_AND_ATTRIBUTES) -> CF_FS_METADATA {
    let times = FILE_BASIC_INFO { CreationTime: time, LastAccessTime: time, LastWriteTime: time, ChangeTime: time, ..Default::default() };
    CF_FS_METADATA { BasicInfo: FILE_BASIC_INFO { FileAttributes: attributes.0, ..times }, FileSize: size }
}

/// One in `folder`: a folder where `size` is negative, a private key where
/// `identity` is 1, and one with a newer version where it is `LONGER` or `NEWER`.
pub(crate) fn placeholder(folder: &Path, name: &str, size: i64, identity: u8) {
    let (name, identity) = (HSTRING::from(name), [identity]);
    let directory = size < 0;
    let attributes = if directory { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let mut made = [CF_PLACEHOLDER_CREATE_INFO {
        RelativeFileName: PCWSTR(name.as_ptr()),
        FsMetadata: metadata(TIME, size.max(0), attributes),
        FileIdentity: identity.as_ptr().cast::<c_void>(),
        FileIdentityLength: 1,
        Flags: CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC
            | if directory { CF_PLACEHOLDER_CREATE_FLAG_DISABLE_ON_DEMAND_POPULATION } else { CF_PLACEHOLDER_CREATE_FLAG_NONE },
        ..Default::default()
    }];
    // SAFETY: the entry and what it points at outlive the call.
    unsafe { CfCreatePlaceholders(&HSTRING::from(folder), &mut made, CF_CREATE_FLAG_NONE, None) }.unwrap();
    made[0].Result.unwrap();
}
