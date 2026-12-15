use std::ffi::c_char;

use libmpv2_sys as sys;

pub const MAX_NODE_DEPTH: usize = 32;
pub const MAX_NODE_ENTRIES: usize = 16_384;
pub const MAX_NODE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum NodeValue {
    #[default]
    None,
    Flag(bool),
    Int(i64),
    Double(f64),
    String(String),
    Array(Vec<NodeValue>),
    Map(Vec<(String, NodeValue)>),
}

impl NodeValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Double(value) => Some(*value),
            Self::Int(value) => Some(*value as f64),
            _ => None,
        }
    }

    /// mpv can expose unknown or out-of-range timestamps from media metadata.
    /// Keep a normal negative preroll at zero but never panic on corrupt input.
    pub(crate) fn media_time(&self) -> Option<std::time::Duration> {
        let seconds = self.as_f64().filter(|v| v.is_finite())?;
        std::time::Duration::try_from_secs_f64(seconds.max(0.0)).ok()
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            Self::Double(value) if value.fract() == 0.0 => Some(*value as i64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Flag(value) => Some(*value),
            Self::String(text) => match text.as_str() {
                "yes" | "true" => Some(true),
                "no" | "false" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_array(&self) -> &[NodeValue] {
        match self {
            Self::Array(items) => items,
            _ => &[],
        }
    }

    pub fn get(&self, key: &str) -> Option<&NodeValue> {
        match self {
            Self::Map(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

struct NodeBudget {
    remaining_entries: usize,
    remaining_bytes: usize,
}

impl NodeBudget {
    fn new() -> Self {
        Self {
            remaining_entries: MAX_NODE_ENTRIES,
            remaining_bytes: MAX_NODE_BYTES,
        }
    }

    fn claim_string(&mut self, input: *const c_char) -> Option<String> {
        if input.is_null() {
            return None;
        }

        let mut length = 0usize;

        while length <= self.remaining_bytes {
            if unsafe { *input.add(length) } == 0 {
                break;
            }
            length += 1;
        }
        if length > self.remaining_bytes {
            return None;
        }

        self.remaining_bytes -= length;

        let bytes = unsafe { std::slice::from_raw_parts(input.cast::<u8>(), length) };
        Some(String::from_utf8_lossy(bytes).into_owned())
    }
}

pub(crate) fn convert_node(node: *const sys::mpv_node) -> NodeValue {
    let mut budget = NodeBudget::new();
    convert_with_budget(node, 0, &mut budget)
}

pub(crate) fn string_from_c(input: *const c_char) -> Option<String> {
    NodeBudget::new().claim_string(input)
}

fn convert_with_budget(
    node: *const sys::mpv_node,
    depth: usize,
    budget: &mut NodeBudget,
) -> NodeValue {
    if node.is_null() || depth >= MAX_NODE_DEPTH || budget.remaining_entries == 0 {
        return NodeValue::None;
    }
    budget.remaining_entries -= 1;

    let node = unsafe { &*node };
    match node.format {
        sys::mpv_format_MPV_FORMAT_STRING => budget
            .claim_string(unsafe { node.u.string })
            .map_or(NodeValue::None, NodeValue::String),
        sys::mpv_format_MPV_FORMAT_FLAG => NodeValue::Flag(unsafe { node.u.flag } != 0),
        sys::mpv_format_MPV_FORMAT_INT64 => NodeValue::Int(unsafe { node.u.int64 }),
        sys::mpv_format_MPV_FORMAT_DOUBLE => NodeValue::Double(unsafe { node.u.double_ }),
        sys::mpv_format_MPV_FORMAT_NODE_ARRAY => {
            convert_array(unsafe { node.u.list }, depth, budget)
        }
        sys::mpv_format_MPV_FORMAT_NODE_MAP => convert_map(unsafe { node.u.list }, depth, budget),
        _ => NodeValue::None,
    }
}

fn list_len(list: *const sys::mpv_node_list) -> Option<usize> {
    if list.is_null() {
        return None;
    }

    let list = unsafe { &*list };
    let count = usize::try_from(list.num).ok()?;

    if count > MAX_NODE_ENTRIES || (count > 0 && list.values.is_null()) {
        return None;
    }
    Some(count)
}

fn convert_array(
    list: *const sys::mpv_node_list,
    depth: usize,
    budget: &mut NodeBudget,
) -> NodeValue {
    let Some(count) = list_len(list) else {
        return NodeValue::None;
    };

    let values = unsafe { (*list).values };
    let items = (0..count)
        .map(|index| convert_with_budget(unsafe { values.add(index) }, depth + 1, budget))
        .collect();
    NodeValue::Array(items)
}

fn convert_map(
    list: *const sys::mpv_node_list,
    depth: usize,
    budget: &mut NodeBudget,
) -> NodeValue {
    let Some(count) = list_len(list) else {
        return NodeValue::None;
    };

    let keys = unsafe { (*list).keys };
    let values = unsafe { (*list).values };

    if count > 0 && keys.is_null() {
        return NodeValue::None;
    }

    let mut entries = Vec::with_capacity(count);

    for index in 0..count {
        let Some(key) = budget.claim_string(unsafe { *keys.add(index) }) else {
            return NodeValue::None;
        };
        let value = convert_with_budget(unsafe { values.add(index) }, depth + 1, budget);

        entries.push((key, value));
    }
    NodeValue::Map(entries)
}

#[cfg(test)]
mod tests {
    use std::{ffi::CString, ptr};

    use super::*;

    fn int_node(value: i64) -> sys::mpv_node {
        sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 { int64: value },
            format: sys::mpv_format_MPV_FORMAT_INT64,
        }
    }

    fn list_node(format: sys::mpv_format, list: &mut sys::mpv_node_list) -> sys::mpv_node {
        sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 {
                list: ptr::from_mut(list),
            },
            format,
        }
    }

    #[test]
    fn converts_scalars_and_maps() {
        let key = CString::new("playlist_entry_id").unwrap();
        let text = CString::new("hello").unwrap();
        let mut keys = [key.as_ptr().cast_mut(), key.as_ptr().cast_mut()];
        let mut values = [
            int_node(9_000_000_005),
            sys::mpv_node {
                u: sys::mpv_node__bindgen_ty_1 {
                    string: text.as_ptr().cast_mut(),
                },
                format: sys::mpv_format_MPV_FORMAT_STRING,
            },
        ];

        let mut map = sys::mpv_node_list {
            num: 2,
            values: values.as_mut_ptr(),
            keys: keys.as_mut_ptr(),
        };

        let node = list_node(sys::mpv_format_MPV_FORMAT_NODE_MAP, &mut map);

        let converted = convert_node(&node);

        assert_eq!(
            converted.get("playlist_entry_id"),
            Some(&NodeValue::Int(9_000_000_005))
        );
        assert_eq!(
            converted,
            NodeValue::Map(vec![
                ("playlist_entry_id".into(), NodeValue::Int(9_000_000_005)),
                (
                    "playlist_entry_id".into(),
                    NodeValue::String("hello".into())
                ),
            ])
        );
    }

    #[test]
    fn sanitizes_invalid_utf8() {
        let bytes = CString::new(vec![b'a', 0xff, b'b']).unwrap();
        let node = sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 {
                string: bytes.as_ptr().cast_mut(),
            },
            format: sys::mpv_format_MPV_FORMAT_STRING,
        };

        let converted = convert_node(&node);

        assert_eq!(converted, NodeValue::String("a\u{fffd}b".into()));
    }

    #[test]
    fn bounds_depth() {
        let mut chain: Vec<sys::mpv_node_list> = Vec::new();
        let mut nodes: Vec<sys::mpv_node> = vec![int_node(1)];

        for _ in 0..MAX_NODE_DEPTH + 4 {
            chain.push(sys::mpv_node_list {
                num: 1,
                values: ptr::null_mut(),
                keys: ptr::null_mut(),
            });
            nodes.push(int_node(0));
        }
        for index in 0..chain.len() {
            chain[index].values = ptr::from_mut(&mut nodes[index]);

            let list = ptr::from_mut(&mut chain[index]);

            nodes[index + 1] = sys::mpv_node {
                u: sys::mpv_node__bindgen_ty_1 { list },
                format: sys::mpv_format_MPV_FORMAT_NODE_ARRAY,
            };
        }

        let converted = convert_node(nodes.last().unwrap());

        let mut depth = 0;
        let mut cursor = &converted;

        while let NodeValue::Array(items) = cursor {
            depth += 1;
            cursor = &items[0];
        }

        assert_eq!(depth, MAX_NODE_DEPTH);
        assert_eq!(cursor, &NodeValue::None);
    }

    #[test]
    fn rejects_oversized_and_malformed_lists() {
        let mut values = [int_node(1)];

        let mut oversized = sys::mpv_node_list {
            num: (MAX_NODE_ENTRIES + 1) as i32,
            values: values.as_mut_ptr(),
            keys: ptr::null_mut(),
        };
        let mut negative = sys::mpv_node_list {
            num: -1,
            values: values.as_mut_ptr(),
            keys: ptr::null_mut(),
        };
        let mut missing_values = sys::mpv_node_list {
            num: 1,
            values: ptr::null_mut(),
            keys: ptr::null_mut(),
        };
        let mut map_without_keys = sys::mpv_node_list {
            num: 1,
            values: values.as_mut_ptr(),
            keys: ptr::null_mut(),
        };

        let oversized = convert_node(&list_node(
            sys::mpv_format_MPV_FORMAT_NODE_ARRAY,
            &mut oversized,
        ));
        let negative = convert_node(&list_node(
            sys::mpv_format_MPV_FORMAT_NODE_ARRAY,
            &mut negative,
        ));
        let missing_values = convert_node(&list_node(
            sys::mpv_format_MPV_FORMAT_NODE_ARRAY,
            &mut missing_values,
        ));
        let map_without_keys = convert_node(&list_node(
            sys::mpv_format_MPV_FORMAT_NODE_MAP,
            &mut map_without_keys,
        ));

        assert_eq!(oversized, NodeValue::None);
        assert_eq!(negative, NodeValue::None);
        assert_eq!(missing_values, NodeValue::None);
        assert_eq!(map_without_keys, NodeValue::None);
    }

    #[test]
    fn entry_budget_is_shared_across_the_tree() {
        let mut leaves: Vec<sys::mpv_node> = (0..MAX_NODE_ENTRIES as i64).map(int_node).collect();

        let mut list = sys::mpv_node_list {
            num: MAX_NODE_ENTRIES as i32,
            values: leaves.as_mut_ptr(),
            keys: ptr::null_mut(),
        };

        let node = list_node(sys::mpv_format_MPV_FORMAT_NODE_ARRAY, &mut list);

        let converted = convert_node(&node);

        let items = converted.as_array();

        assert_eq!(items.len(), MAX_NODE_ENTRIES);
        assert_eq!(
            items[MAX_NODE_ENTRIES - 2],
            NodeValue::Int(MAX_NODE_ENTRIES as i64 - 2)
        );
        assert_eq!(items[MAX_NODE_ENTRIES - 1], NodeValue::None);
    }
}
