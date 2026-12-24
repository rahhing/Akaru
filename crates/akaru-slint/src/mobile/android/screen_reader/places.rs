use std::{collections::HashMap, ptr::NonNull};

use accesskit::NodeId;
use i_slint_core::{
    item_tree::{ItemTreeRc, ItemTreeRef, ItemTreeWeak},
    items::ItemRc,
};

const INDEX_BITS: u32 = 32;

#[derive(Default)]
pub struct Places {
    numbers: HashMap<NonNull<u8>, u32>,
    trees: HashMap<u32, ItemTreeWeak>,
    last: u32,
}

impl Places {
    pub fn node(&mut self, item: &ItemRc) -> NodeId {
        let tree = item.item_tree();
        let number = *self
            .numbers
            .entry(ItemTreeRef::as_ptr(ItemTreeRc::borrow(tree)))
            .or_insert_with(|| {
                self.last += 1;
                self.trees.insert(self.last, ItemTreeRc::downgrade(tree));
                self.last
            });

        NodeId(u64::from(number) << INDEX_BITS | u64::from(item.index()))
    }

    pub fn item(&self, node: NodeId) -> Option<ItemRc> {
        let number = (node.0 >> INDEX_BITS) as u32;
        let index = node.0 as u32;
        let tree = self.trees.get(&number)?.upgrade()?;

        Some(ItemRc::new(tree, index))
    }

    pub fn forget_the_gone(&mut self) {
        self.trees.retain(|_, tree| tree.upgrade().is_some());
        self.numbers
            .retain(|_, number| self.trees.contains_key(number));
    }
}
