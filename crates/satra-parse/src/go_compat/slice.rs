const POINTER_SIZE: usize = 8;
const GROWTH_THRESHOLD: usize = 256;
const MAX_SMALL_SIZE: usize = 32_768;
const MALLOC_HEADER_SIZE: usize = 8;
const MIN_SIZE_FOR_MALLOC_HEADER: usize = 512;
const PAGE_SIZE: usize = 8_192;

const SIZE_CLASSES: [usize; 67] = [
    8, 16, 24, 32, 48, 64, 80, 96, 112, 128, 144, 160, 176, 192, 208, 224, 240, 256, 288, 320, 352,
    384, 416, 448, 480, 512, 576, 640, 704, 768, 896, 1024, 1152, 1280, 1408, 1536, 1792, 2048,
    2304, 2688, 3072, 3200, 3456, 4096, 4864, 5376, 6144, 6528, 6784, 6912, 8192, 9472, 9728,
    10240, 10880, 12288, 13568, 14336, 16384, 18432, 19072, 20480, 21760, 24576, 27264, 28672,
    32768,
];

pub(crate) fn grown_pointer_capacity(old_capacity: usize, new_len: usize) -> usize {
    let requested = next_capacity(new_len, old_capacity);

    rounded_allocation_size(requested * POINTER_SIZE) / POINTER_SIZE
}

pub(crate) fn capacity_after_pushes(count: usize) -> usize {
    let mut capacity = 0;

    for len in 1..=count {
        if len > capacity {
            capacity = grown_pointer_capacity(capacity, len);
        }
    }
    capacity
}

fn next_capacity(new_len: usize, old_capacity: usize) -> usize {
    let doubled = old_capacity * 2;

    if new_len > doubled {
        return new_len;
    }
    if old_capacity < GROWTH_THRESHOLD {
        return doubled;
    }

    let mut capacity = old_capacity;

    while capacity < new_len {
        capacity += (capacity + 3 * GROWTH_THRESHOLD) >> 2;
    }
    capacity
}

fn rounded_allocation_size(size: usize) -> usize {
    if size > MAX_SMALL_SIZE - MALLOC_HEADER_SIZE {
        return size.div_ceil(PAGE_SIZE) * PAGE_SIZE;
    }

    let header = if size > MIN_SIZE_FOR_MALLOC_HEADER {
        MALLOC_HEADER_SIZE
    } else {
        0
    };
    let requested = size + header;
    let class_size = SIZE_CLASSES
        .iter()
        .copied()
        .find(|&class_size| class_size >= requested)
        .unwrap_or(MAX_SMALL_SIZE);

    class_size - header
}
