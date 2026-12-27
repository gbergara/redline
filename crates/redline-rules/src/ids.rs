//! Redline entity families: zero-sized marker kinds plus stable type aliases.

use dzygar_core::{EntityId, EntityKind};

pub enum CountryKind {}
impl EntityKind for CountryKind {}
pub type CountryId = EntityId<CountryKind>;

pub enum StateKind {}
impl EntityKind for StateKind {}
pub type StateId = EntityId<StateKind>;

pub enum FrontKind {}
impl EntityKind for FrontKind {}
pub type FrontId = EntityId<FrontKind>;

pub enum EdgeKind {}
impl EntityKind for EdgeKind {}
pub type EdgeId = EntityId<EdgeKind>;
