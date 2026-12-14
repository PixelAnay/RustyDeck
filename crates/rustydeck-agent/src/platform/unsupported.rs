//! Adapter for operating systems without an implementation yet. Every call returns `NotSupported`.

use super::{
    MasterVolume, MediaCallback, MediaCmd, MediaControl, PlatformError, VolumeCallback,
    VolumeSnapshot, WatchGuard,
};

pub struct Unsupported;

impl MediaControl for Unsupported {
    fn supported(&self) -> bool {
        false
    }

    fn command(&self, _: MediaCmd) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported)
    }

    fn watch(&self, _: usize, _: MediaCallback) -> Result<WatchGuard, PlatformError> {
        Err(PlatformError::NotSupported)
    }
}

impl MasterVolume for Unsupported {
    fn supported(&self) -> bool {
        false
    }

    fn get(&self) -> Result<VolumeSnapshot, PlatformError> {
        Err(PlatformError::NotSupported)
    }

    fn set_level(&self, _: f32) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported)
    }

    fn set_muted(&self, _: bool) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported)
    }

    fn watch(&self, _: VolumeCallback) -> Result<WatchGuard, PlatformError> {
        Err(PlatformError::NotSupported)
    }
}
