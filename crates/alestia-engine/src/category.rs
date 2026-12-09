//! Hierarchical user-defined object categories (`FR-021`).
//!
//! Matches Celestia's `UserCategory` / `UserCategoryManager` (`src/celengine/category.cpp`
//! and `test/unit/category_test.cpp`).

use std::collections::{BTreeMap, BTreeSet};

use crate::disposition::CatalogNumber;

/// Identifier for a [`UserCategory`] managed by [`UserCategoryManager`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserCategoryId(u32);

impl UserCategoryId {
    /// Sentinel value representing an invalid or missing category identifier.
    pub const INVALID: Self = Self(u32::MAX);

    /// Return the underlying numeric ID.
    #[must_use]
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// Construct a [`UserCategoryId`] from a raw integer value (primarily for testing).
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// Return `true` when this ID is not [`Self::INVALID`].
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 != Self::INVALID.0
    }
}

/// Reference to an astronomical object that can belong to one or more categories.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CategoryObject {
    /// Star identified by its catalog number (HIP / Tycho / auto ID).
    Star(CatalogNumber),
    /// Solar-system body identified by its canonical slash-delimited path (e.g. `"Sol/Earth"`).
    Body(String),
    /// Deep-sky object identified by its catalog number.
    Dso(CatalogNumber),
}

/// A single node in the hierarchical category tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserCategory {
    id: UserCategoryId,
    name: String,
    domain: String,
    parent: UserCategoryId,
    children: Vec<UserCategoryId>,
    members: BTreeSet<CategoryObject>,
}

impl UserCategory {
    /// Category identifier.
    #[must_use]
    pub const fn id(&self) -> UserCategoryId {
        self.id
    }

    /// Category display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Localization/catalog domain associated with this category.
    #[must_use]
    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// Parent category ID, or [`UserCategoryId::INVALID`] for root categories.
    #[must_use]
    pub const fn parent(&self) -> UserCategoryId {
        self.parent
    }

    /// Direct child categories.
    #[must_use]
    pub fn children(&self) -> &[UserCategoryId] {
        &self.children
    }

    /// Objects belonging to this category.
    #[must_use]
    pub const fn members(&self) -> &BTreeSet<CategoryObject> {
        &self.members
    }
}

/// Owned registry managing hierarchical [`UserCategory`] trees and object memberships.
#[derive(Clone, Debug, Default)]
pub struct UserCategoryManager {
    slots: Vec<Option<UserCategory>>,
    free_slots: Vec<u32>,
    name_index: BTreeMap<String, UserCategoryId>,
    roots: BTreeSet<UserCategoryId>,
    active: BTreeSet<UserCategoryId>,
    object_categories: BTreeMap<CategoryObject, Vec<UserCategoryId>>,
}

impl UserCategoryManager {
    /// Create an empty [`UserCategoryManager`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free_slots: Vec::new(),
            name_index: BTreeMap::new(),
            roots: BTreeSet::new(),
            active: BTreeSet::new(),
            object_categories: BTreeMap::new(),
        }
    }

    /// Create a new category with optional `parent` (pass [`UserCategoryId::INVALID`] for a root).
    ///
    /// Returns [`UserCategoryId::INVALID`] if `name` is empty, already exists, or `parent` is
    /// valid-looking yet not currently active.
    pub fn create(&mut self, name: &str, parent: UserCategoryId, domain: &str) -> UserCategoryId {
        if name.is_empty() || self.name_index.contains_key(name) {
            return UserCategoryId::INVALID;
        }

        if parent.is_valid() && self.get(parent).is_none() {
            return UserCategoryId::INVALID;
        }

        let id = if let Some(reused) = self.free_slots.pop() {
            UserCategoryId(reused)
        } else {
            let Ok(next_raw) = u32::try_from(self.slots.len()) else {
                return UserCategoryId::INVALID;
            };
            if next_raw == UserCategoryId::INVALID.0 {
                return UserCategoryId::INVALID;
            }
            self.slots.push(None);
            UserCategoryId(next_raw)
        };

        let category = UserCategory {
            id,
            name: name.to_owned(),
            domain: domain.to_owned(),
            parent,
            children: Vec::new(),
            members: BTreeSet::new(),
        };

        let slot_idx = id.0 as usize;
        self.slots[slot_idx] = Some(category);
        self.name_index.insert(name.to_owned(), id);
        self.active.insert(id);

        if parent.is_valid() {
            if let Some(parent_cat) = self.slots[parent.0 as usize].as_mut() {
                parent_cat.children.push(id);
            }
        } else {
            self.roots.insert(id);
        }

        id
    }

    /// Look up an existing category by `name`, or create it as a root category if absent.
    pub fn find_or_add(&mut self, name: &str, domain: &str) -> UserCategoryId {
        let existing = self.find(name);
        if existing.is_valid() {
            existing
        } else {
            self.create(name, UserCategoryId::INVALID, domain)
        }
    }

    /// Destroy a category if it exists and has no child categories.
    ///
    /// Removes the category from all member objects and returns its ID slot to the free list.
    pub fn destroy(&mut self, id: UserCategoryId) -> bool {
        let Some(cat) = self.get(id) else {
            return false;
        };
        if !cat.children.is_empty() {
            return false;
        }

        let Some(removed) = self.slots[id.0 as usize].take() else {
            return false;
        };

        self.name_index.remove(&removed.name);
        self.roots.remove(&id);
        self.active.remove(&id);

        if removed.parent.is_valid()
            && let Some(parent_cat) = self.slots[removed.parent.0 as usize].as_mut()
        {
            parent_cat.children.retain(|&child| child != id);
        }

        for member in &removed.members {
            let remove_key = if let Some(cats) = self.object_categories.get_mut(member) {
                cats.retain(|&c| c != id);
                cats.is_empty()
            } else {
                false
            };
            if remove_key {
                self.object_categories.remove(member);
            }
        }

        self.free_slots.push(id.0);
        true
    }

    /// Find a category by exact name, returning [`UserCategoryId::INVALID`] if not found.
    #[must_use]
    pub fn find(&self, name: &str) -> UserCategoryId {
        self.name_index
            .get(name)
            .copied()
            .unwrap_or(UserCategoryId::INVALID)
    }

    /// Borrow a category by ID.
    #[must_use]
    pub fn get(&self, id: UserCategoryId) -> Option<&UserCategory> {
        if !id.is_valid() {
            return None;
        }
        self.slots.get(id.0 as usize).and_then(Option::as_ref)
    }

    /// Set of top-level (root) category IDs.
    #[must_use]
    pub const fn roots(&self) -> &BTreeSet<UserCategoryId> {
        &self.roots
    }

    /// Set of all active category IDs.
    #[must_use]
    pub const fn active(&self) -> &BTreeSet<UserCategoryId> {
        &self.active
    }

    /// Add `object` to `category_id`. Returns `false` if the category does not exist
    /// or `object` is already a member.
    pub fn add_object(&mut self, object: CategoryObject, category_id: UserCategoryId) -> bool {
        if !category_id.is_valid() {
            return false;
        }
        let Some(Some(cat)) = self.slots.get_mut(category_id.0 as usize) else {
            return false;
        };
        if !cat.members.insert(object.clone()) {
            return false;
        }
        self.object_categories
            .entry(object)
            .or_default()
            .push(category_id);
        true
    }

    /// Remove `object` from `category_id`. Returns `false` if not present.
    pub fn remove_object(&mut self, object: &CategoryObject, category_id: UserCategoryId) -> bool {
        if !category_id.is_valid() {
            return false;
        }
        let Some(Some(cat)) = self.slots.get_mut(category_id.0 as usize) else {
            return false;
        };
        if !cat.members.remove(object) {
            return false;
        }
        let remove_key = if let Some(cats) = self.object_categories.get_mut(object) {
            cats.retain(|&c| c != category_id);
            cats.is_empty()
        } else {
            false
        };
        if remove_key {
            self.object_categories.remove(object);
        }
        true
    }

    /// Remove `object` from every category it currently belongs to.
    pub fn clear_categories(&mut self, object: &CategoryObject) {
        if let Some(cats) = self.object_categories.remove(object) {
            for id in cats {
                if let Some(Some(cat)) = self.slots.get_mut(id.0 as usize) {
                    cat.members.remove(object);
                }
            }
        }
    }

    /// Return the slice of categories containing `object`, or `None` if it belongs to none.
    #[must_use]
    pub fn get_categories(&self, object: &CategoryObject) -> Option<&[UserCategoryId]> {
        self.object_categories.get(object).map(Vec::as_slice)
    }

    /// Return `true` if `object` belongs to `category_id`.
    #[must_use]
    pub fn is_in_category(&self, object: &CategoryObject, category_id: UserCategoryId) -> bool {
        self.object_categories
            .get(object)
            .is_some_and(|cats| cats.contains(&category_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_subcategory_lifecycle() -> Result<(), String> {
        let mut manager = UserCategoryManager::new();
        let cat_id = manager.create("foo", UserCategoryId::INVALID, "");
        assert!(cat_id.is_valid());
        assert!(manager.roots().contains(&cat_id));
        assert!(manager.active().contains(&cat_id));
        assert_eq!(manager.find("foo"), cat_id);

        let cat = manager.get(cat_id).ok_or("missing foo")?;
        assert_eq!(cat.name(), "foo");
        assert_eq!(cat.children(), []);
        assert_eq!(cat.members(), &BTreeSet::new());

        // Duplicate name rejected
        assert_eq!(
            manager.create("foo", UserCategoryId::INVALID, ""),
            UserCategoryId::INVALID
        );

        // Subcategory
        let child_id = manager.create("bar", cat_id, "");
        assert!(child_id.is_valid());
        assert_ne!(child_id, cat_id);
        let parent = manager.get(cat_id).ok_or("missing parent")?;
        assert_eq!(parent.children(), &[child_id]);
        assert!(!manager.roots().contains(&child_id));
        assert!(manager.active().contains(&child_id));
        assert_eq!(manager.find("bar"), child_id);
        Ok(())
    }

    #[test]
    fn create_with_invalid_parent_fails() {
        let mut manager = UserCategoryManager::new();
        let id = manager.create("foo", UserCategoryId::from_raw(12345), "");
        assert_eq!(id, UserCategoryId::INVALID);
    }

    #[test]
    fn destroy_reuses_id_and_name() {
        let mut manager = UserCategoryManager::new();
        let id1 = manager.create("foo", UserCategoryId::INVALID, "");
        let id2 = manager.create("bar", UserCategoryId::INVALID, "");
        assert!(id1.is_valid() && id2.is_valid());

        assert!(manager.destroy(id1));
        assert!(!manager.roots().contains(&id1));
        assert!(!manager.active().contains(&id1));
        assert_eq!(manager.find("foo"), UserCategoryId::INVALID);
        assert!(manager.get(id1).is_none());
        assert_eq!(manager.create("baz", id1, ""), UserCategoryId::INVALID);

        // Reuses freed slot ID
        let id3 = manager.create("baz", UserCategoryId::INVALID, "");
        assert_eq!(id3, id1);
        assert_eq!(manager.find("baz"), id3);

        let id4 = manager.create("qux", UserCategoryId::INVALID, "");
        assert!(id4.is_valid());
        assert_ne!(id4, id2);
        assert_ne!(id4, id3);

        // Reuses freed name
        let id5 = manager.create("foo", UserCategoryId::INVALID, "");
        assert!(id5.is_valid());
        assert_eq!(manager.find("foo"), id5);
    }

    #[test]
    fn cannot_destroy_category_with_children() {
        let mut manager = UserCategoryManager::new();
        let parent = manager.create("foo", UserCategoryId::INVALID, "");
        let child = manager.create("bar", parent, "");
        assert!(parent.is_valid() && child.is_valid());

        assert!(!manager.destroy(parent));
        assert!(manager.get(parent).is_some());
        assert_eq!(manager.find("foo"), parent);
        assert!(manager.roots().contains(&parent));
        assert!(manager.active().contains(&parent));
    }

    #[test]
    fn object_membership_operations() -> Result<(), String> {
        let mut manager = UserCategoryManager::new();
        let cat = manager.create("foo", UserCategoryId::INVALID, "");
        let obj = CategoryObject::Star(12345);

        assert!(manager.add_object(obj.clone(), cat));
        assert_eq!(manager.get_categories(&obj), Some(&[cat][..]));
        assert!(manager.is_in_category(&obj, cat));
        assert!(
            manager
                .get(cat)
                .ok_or("missing cat")?
                .members()
                .contains(&obj)
        );

        // Cannot add twice
        assert!(!manager.add_object(obj.clone(), cat));

        // Remove object
        assert!(manager.remove_object(&obj, cat));
        assert_eq!(manager.get_categories(&obj), None);
        assert_eq!(
            manager.get(cat).ok_or("missing cat")?.members(),
            &BTreeSet::new()
        );

        // Clear categories
        assert!(manager.add_object(obj.clone(), cat));
        manager.clear_categories(&obj);
        assert_eq!(manager.get_categories(&obj), None);
        assert_eq!(
            manager.get(cat).ok_or("missing cat")?.members(),
            &BTreeSet::new()
        );

        // Destroy clears object reference
        assert!(manager.add_object(obj.clone(), cat));
        assert!(manager.destroy(cat));
        assert_eq!(manager.get_categories(&obj), None);
        Ok(())
    }
}
