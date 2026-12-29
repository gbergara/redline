//! Pack manifests and pinned pack sets (paper §11): the unit of shipping, versioning and
//! modding. A save pins one 32-byte `pack_hash` over every loaded pack's content hash.

use crate::profile::REDLINE_PROFILE;

/// Numeric localisation key. Packs never carry prose; the UI resolves `LocKey` against the
/// active locale catalogue.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct LocKey(pub u32);

/// One lazy-loadable content module (world, econ, politics, blocs, policy, history, tech, war).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleRef {
    pub name: u16,
    pub schema: u16,
    pub bytes: u32,
    pub hash: [u8; 32],
}

/// Stable pack identity (ASCII bytes, e.g. `core.world`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackId(pub Box<str>);

/// Manifest of one compiled pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackManifest {
    pub id: PackId,
    pub version: u16,
    /// Compiler schema version.
    pub schema: u16,
    /// Bumped whenever a game rule's semantics change.
    pub rule_version: u16,
    /// blake3 over the packed modules.
    pub content_hash: [u8; 32],
    pub modules: Box<[ModuleRef]>,
    /// Localisation table hash (never hashed into world state).
    pub loc_hash: [u8; 32],
}

impl PackManifest {
    /// Canonical manifest bytes used to derive the pack set hash.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.modules.len() * 44);
        out.extend_from_slice(&(self.id.0.len() as u16).to_le_bytes());
        out.extend_from_slice(self.id.0.as_bytes());
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&self.schema.to_le_bytes());
        out.extend_from_slice(&self.rule_version.to_le_bytes());
        out.extend_from_slice(&self.content_hash);
        out.extend_from_slice(&(self.modules.len() as u32).to_le_bytes());
        for m in &self.modules {
            out.extend_from_slice(&m.name.to_le_bytes());
            out.extend_from_slice(&m.schema.to_le_bytes());
            out.extend_from_slice(&m.bytes.to_le_bytes());
            out.extend_from_slice(&m.hash);
        }
        out.extend_from_slice(&self.loc_hash);
        out
    }

    /// blake3 over the canonical manifest bytes.
    pub fn manifest_hash(&self) -> [u8; 32] {
        *blake3::hash(&self.canonical_bytes()).as_bytes()
    }
}

/// The pinned set of packs loaded for a campaign. The combined hash does not depend on load
/// order: manifests are ordered by `PackId` before hashing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackSet {
    manifests: Vec<PackManifest>,
}

impl PackSet {
    pub fn new(mut manifests: Vec<PackManifest>) -> Self {
        manifests.sort_by(|a, b| a.id.cmp(&b.id));
        Self { manifests }
    }

    pub fn manifests(&self) -> &[PackManifest] {
        &self.manifests
    }

    /// Combined 32-byte pack hash pinned in the save manifest.
    pub fn pack_hash(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(REDLINE_PROFILE.pack_hash_label);
        h.update(&(self.manifests.len() as u32).to_le_bytes());
        for m in &self.manifests {
            let bytes = m.canonical_bytes();
            h.update(&(bytes.len() as u32).to_le_bytes());
            h.update(&bytes);
        }
        *h.finalize().as_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str, version: u16) -> PackManifest {
        PackManifest {
            id: PackId(id.into()),
            version,
            schema: 1,
            rule_version: 2,
            content_hash: [7; 32],
            modules: vec![ModuleRef {
                name: 1,
                schema: 1,
                bytes: 100,
                hash: [3; 32],
            }]
            .into_boxed_slice(),
            loc_hash: [9; 32],
        }
    }

    #[test]
    fn pack_hash_is_order_independent_and_version_sensitive() {
        let a = manifest("core.world", 1);
        let b = manifest("core.econ", 1);
        let set1 = PackSet::new(vec![a.clone(), b.clone()]);
        let set2 = PackSet::new(vec![b.clone(), a.clone()]);
        assert_eq!(set1.pack_hash(), set2.pack_hash());
        assert_ne!(set1.pack_hash(), PackSet::new(vec![a.clone()]).pack_hash());
        assert_ne!(
            set1.pack_hash(),
            PackSet::new(vec![a, manifest("core.econ", 2)]).pack_hash()
        );
        assert_eq!(
            PackSet::default().pack_hash(),
            PackSet::new(vec![]).pack_hash()
        );
        assert_ne!(PackSet::default().pack_hash(), [0u8; 32]);
    }

    #[test]
    fn manifest_hash_changes_with_any_field() {
        let m = manifest("core.history", 1);
        let h = m.manifest_hash();
        let mut m2 = m.clone();
        m2.loc_hash[0] ^= 1; // loc hash is still part of the manifest identity
        assert_ne!(m2.manifest_hash(), h);
        let mut m3 = m.clone();
        m3.modules[0].bytes += 1;
        assert_ne!(m3.manifest_hash(), h);
    }
}
