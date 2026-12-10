use crate::{
    go_compat::slice::{capacity_after_pushes, grown_pointer_capacity},
    habari::token::{Identity, Token},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TokenId(usize);

#[derive(Clone, Copy, Debug)]
pub(super) struct ListView {
    array: usize,
    len: usize,
}

impl ListView {
    pub(super) fn len(self) -> usize {
        self.len
    }
}

struct BackingArray {
    slots: Vec<TokenId>,
    capacity: usize,
}

pub(super) struct TokenList {
    tokens: Vec<Token>,
    arrays: Vec<BackingArray>,
    current: ListView,
    next_identity: u32,
}

impl TokenList {
    pub(super) fn new() -> Self {
        Self {
            tokens: Vec::new(),
            arrays: vec![BackingArray {
                slots: Vec::new(),
                capacity: 0,
            }],
            current: ListView { array: 0, len: 0 },
            next_identity: 0,
        }
    }

    pub(super) fn create(&mut self, value: impl Into<String>) -> TokenId {
        let identity = Identity(self.next_identity);

        self.next_identity += 1;

        self.store(Token::new(identity, value.into()))
    }

    pub(super) fn store(&mut self, token: Token) -> TokenId {
        self.tokens.push(token);
        TokenId(self.tokens.len() - 1)
    }

    pub(super) fn fill(&mut self, ids: Vec<TokenId>) {
        let capacity = capacity_after_pushes(ids.len());
        let len = ids.len();

        self.arrays.push(BackingArray {
            slots: ids,
            capacity,
        });
        self.current = ListView {
            array: self.arrays.len() - 1,
            len,
        };
    }

    pub(super) fn get(&self, id: TokenId) -> &Token {
        &self.tokens[id.0]
    }

    pub(super) fn get_mut(&mut self, id: TokenId) -> &mut Token {
        &mut self.tokens[id.0]
    }

    pub(super) fn view(&self) -> ListView {
        self.current
    }

    pub(super) fn read(&self, view: ListView, position: usize) -> TokenId {
        self.arrays[view.array].slots[position]
    }

    pub(super) fn len(&self) -> isize {
        self.current.len as isize
    }

    pub(super) fn ids(&self) -> Vec<TokenId> {
        self.slots().to_vec()
    }

    fn slots(&self) -> &[TokenId] {
        &self.arrays[self.current.array].slots[..self.current.len]
    }

    pub(super) fn at(&self, index: isize) -> Option<TokenId> {
        usize::try_from(index)
            .ok()
            .filter(|&position| position < self.current.len)
            .map(|position| self.read(self.current, position))
    }

    pub(super) fn index_of(&self, id: TokenId) -> isize {
        let identity = self.get(id).identity;

        self.slots()
            .iter()
            .position(|&candidate| self.get(candidate).identity == identity)
            .map_or(-1, |position| position as isize)
    }

    pub(super) fn find_by_identity(&self, identity: Identity) -> Option<TokenId> {
        self.slots()
            .iter()
            .copied()
            .find(|&candidate| self.get(candidate).identity == identity)
    }

    pub(super) fn overwrite_at(&mut self, index: usize, id: TokenId) {
        let array = self.current.array;

        self.arrays[array].slots[index] = id;
    }

    pub(super) fn remove_at(&mut self, index: isize) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };

        if index >= self.current.len {
            return;
        }

        let tail = self.slots()[index + 1..].to_vec();

        self.append_after_prefix(index, tail);
    }

    pub(super) fn replace_with_many(&mut self, index: isize, replacements: &[TokenId]) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };

        if index >= self.current.len {
            return;
        }

        self.remove_at(index as isize);

        let mut inserted = replacements.to_vec();

        inserted.extend_from_slice(&self.slots()[index..]);
        self.append_after_prefix(index, inserted);
    }

    pub(super) fn keep_prefix_and_suffix(&mut self, prefix_len: usize, suffix_start: usize) {
        let suffix = self.slots()[suffix_start..].to_vec();

        self.append_after_prefix(prefix_len, suffix);
    }

    fn append_after_prefix(&mut self, prefix_len: usize, elements: Vec<TokenId>) {
        let new_len = prefix_len + elements.len();
        let current = self.current;
        let capacity = self.arrays[current.array].capacity;

        if new_len <= capacity {
            let slots = &mut self.arrays[current.array].slots;

            for (offset, element) in elements.into_iter().enumerate() {
                let position = prefix_len + offset;
                if position < slots.len() {
                    slots[position] = element;
                } else {
                    slots.push(element);
                }
            }
            self.current.len = new_len;
            return;
        }

        let mut slots = self.arrays[current.array].slots[..prefix_len].to_vec();

        slots.extend(elements);
        self.arrays.push(BackingArray {
            slots,
            capacity: grown_pointer_capacity(capacity, new_len),
        });
        self.current = ListView {
            array: self.arrays.len() - 1,
            len: new_len,
        };
    }
}
