//! Parcel: the binder-marshalled data buffer.
//!
//! Holds a flat byte buffer plus an inline record of any embedded flat
//! binder objects, mirroring the kernel's data/offsets split in a
//! single-process model.

use crate::protocol::FLAT_BINDER_OBJECT_SIZE;

/// A flat binder object embedded in a parcel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatBinderObject {
    /// `BINDER_TYPE_BINDER` (local object) or `BINDER_TYPE_HANDLE`
    /// (proxy reference).
    pub type_: u32,
    pub flags: u32,
    pub cookie: u32,
    /// Native pointer (local object) or handle (proxy reference).
    pub binder: u32,
}

/// Error while marshalling or unmarshalling a parcel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParcelError {
    ShortBuffer,
}

/// A parcel of marshalled data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parcel {
    data: Vec<u8>,
    objects: Vec<FlatBinderObject>,
    pos: usize,
}

impl Default for Parcel {
    fn default() -> Self {
        Self::new()
    }
}

impl Parcel {
    pub fn new() -> Self {
        Self {
            data: Vec::new(),
            objects: Vec::new(),
            pos: 0,
        }
    }

    /// Append a little-endian u32.
    pub fn write_u32(&mut self, v: u32) {
        let b = v.to_le_bytes();
        self.data.extend_from_slice(&b);
        self.pos += 4;
    }

    /// Read a little-endian u32 at the current position.
    pub fn read_u32(&mut self) -> Result<u32, ParcelError> {
        if self.pos.checked_add(4).is_none_or(|end| end > self.data.len()) {
            return Err(ParcelError::ShortBuffer);
        }
        let v = u32::from_le_bytes([
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ]);
        self.pos += 4;
        Ok(v)
    }

    /// Append a flat binder object (20 bytes inline) and remember it.
    /// Returns the byte offset where the object starts.
    pub fn write_strong_binder(&mut self, obj: &FlatBinderObject) -> usize {
        let off = self.pos;
        self.objects.push(obj.clone());
        self.write_u32(obj.type_);
        self.write_u32(obj.flags);
        self.write_u32(obj.cookie);
        self.write_u32(obj.binder);
        self.write_u32(0); // __pad
        off
    }

    /// Read a flat binder object at the current position.
    pub fn read_strong_binder(&mut self) -> Result<FlatBinderObject, ParcelError> {
        if self.data.len() - self.pos < FLAT_BINDER_OBJECT_SIZE {
            return Err(ParcelError::ShortBuffer);
        }
        let type_ = self.read_u32()?;
        let flags = self.read_u32()?;
        let cookie = self.read_u32()?;
        let binder = self.read_u32()?;
        let _pad = self.read_u32()?;
        Ok(FlatBinderObject {
            type_,
            flags,
            cookie,
            binder,
        })
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn objects(&self) -> &[FlatBinderObject] {
        &self.objects
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn set_data_position(&mut self, pos: usize) {
        self.pos = pos.min(self.data.len());
    }

    pub fn data_position(&self) -> usize {
        self.pos
    }
}
